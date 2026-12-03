//! 확장 모드(--bridge): 평소 쓰는 Chrome 의 확장 프로그램이 POST 하는 응답을 받는 로컬 서버.
//! 약속은 src/shared/protocol.ts (확장 프로그램은 JS 로 남는다)
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc::UnboundedSender;

pub const BRIDGE_HOST: &str = "127.0.0.1";
pub const BRIDGE_PORT: u16 = 7878;
const INGEST_PATH: &str = "/ingest";
/// 일반 웹 페이지가 localhost 로 가짜 데이터를 POST 하지 못하게 하는 커스텀 헤더.
/// 웹 페이지에서 이 헤더를 붙이면 CORS preflight 가 필요해지는데, 브리지는 preflight 에 응답하지 않는다
const BRIDGE_HEADER: &str = "x-tl-bridge";
const MAX_BODY_BYTES: usize = 20 * 1024 * 1024;
const MAX_HEAD_BYTES: usize = 64 * 1024;

/// 확장이 보낸 응답 하나
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    /// HomeTimeline / HomeLatestTimeline (영문자만. 아니면 "unknown")
    pub operation: String,
    pub captured_at: i64,
    pub body: Value,
}

/// 받은 것: 응답, 또는 받았지만 쓸 수 없는 것(경고로 보여준다)
pub type Received = Result<Capture, String>;

fn parse_payload(bytes: &[u8]) -> Received {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("payload rejected: {e}"))?;
    let body = v.get("body").cloned().ok_or("payload rejected: missing body")?;
    // 파일 이름(--dump)에 쓰므로 영문자만 받는다
    let operation = v["operation"]
        .as_str()
        .filter(|op| !op.is_empty() && op.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or("unknown")
        .to_owned();
    Ok(Capture { operation, captured_at: v["capturedAt"].as_i64().unwrap_or_else(crate::render::now_ms), body })
}

/// 연결 하나를 처리한다. 확장에서 온 요청이면 응답(204)하고 받은 것을 돌려준다
pub async fn handle<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S) -> Option<Received> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return None;
        }
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut request = lines.next().unwrap_or_default().split(' ');
    let (method, path) = (request.next().unwrap_or_default(), request.next().unwrap_or_default());
    let header = |name: &str| {
        head.split("\r\n").skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    };
    let reply = async |stream: &mut S, status: &str| {
        let _ = stream
            .write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
            .await;
        let _ = stream.shutdown().await;
    };
    // 확장에서 오는 요청만 받는다. preflight(OPTIONS)에는 응답하지 않으므로 일반 웹 페이지는 이 헤더를 붙일 수 없다
    if method != "POST" || path != INGEST_PATH || header(BRIDGE_HEADER).as_deref() != Some("1") {
        reply(&mut stream, "404 Not Found").await;
        return None;
    }
    let Some(length) = header("content-length").and_then(|v| v.parse::<usize>().ok()) else {
        reply(&mut stream, "411 Length Required").await;
        return None;
    };
    if length > MAX_BODY_BYTES {
        reply(&mut stream, "413 Payload Too Large").await;
        return None;
    }
    let mut body = buf.split_off(head_end);
    while body.len() < length {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(length);
    reply(&mut stream, "204 No Content").await;
    Some(parse_payload(&body))
}

/// 127.0.0.1:7878 을 연다
pub async fn bind() -> Result<TcpListener, String> {
    TcpListener::bind((BRIDGE_HOST, BRIDGE_PORT)).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            format!("port {BRIDGE_PORT} already in use")
        } else {
            e.to_string()
        }
    })
}

/// 연결을 받는다. 받은 것은 out 으로 보낸다
pub async fn serve(listener: TcpListener, out: UnboundedSender<Received>) -> Result<(), String> {
    loop {
        let (stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let out = out.clone();
        tokio::spawn(async move {
            if let Some(received) = handle(stream).await {
                let _ = out.send(received);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn send(request: &str) -> (String, Option<Received>) {
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let task = tokio::spawn(handle(server));
        client.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).await.unwrap();
        (response, task.await.unwrap())
    }

    fn post(headers: &str, body: &str) -> String {
        format!("POST /ingest HTTP/1.1\r\nHost: 127.0.0.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len())
    }

    #[tokio::test]
    async fn accepts_extension_posts() {
        let payload = json!({ "operation": "HomeTimeline", "url": "u", "capturedAt": 5, "body": { "data": 1 } });
        let (response, got) = send(&post("X-TL-Bridge: 1\r\n", &payload.to_string())).await;
        assert!(response.starts_with("HTTP/1.1 204"), "{response}");
        let capture = Capture { operation: "HomeTimeline".into(), captured_at: 5, body: json!({ "data": 1 }) };
        assert_eq!(got, Some(Ok(capture)));
    }

    #[tokio::test]
    async fn rejects_other_requests() {
        // 헤더 없음 (일반 웹 페이지), 다른 경로, preflight
        let (response, got) = send(&post("", "{}")).await;
        assert!(response.starts_with("HTTP/1.1 404") && got.is_none());
        let (response, _) = send("GET /ingest HTTP/1.1\r\nx-tl-bridge: 1\r\n\r\n").await;
        assert!(response.starts_with("HTTP/1.1 404"));
        let (response, _) = send("OPTIONS /ingest HTTP/1.1\r\n\r\n").await;
        assert!(response.starts_with("HTTP/1.1 404"));
        let too_big =
            format!("POST /ingest HTTP/1.1\r\nx-tl-bridge: 1\r\nContent-Length: {}\r\n\r\n", MAX_BODY_BYTES + 1);
        let (response, got) = send(&too_big).await;
        assert!(response.starts_with("HTTP/1.1 413") && got.is_none());
    }

    #[tokio::test]
    async fn bad_payloads_are_reported() {
        let (_, got) = send(&post("x-tl-bridge: 1\r\n", "not json")).await;
        assert!(matches!(got, Some(Err(e)) if e.starts_with("payload rejected")));
        let (_, got) = send(&post("x-tl-bridge: 1\r\n", r#"{"operation":"../x","body":{}}"#)).await;
        assert_eq!(got.unwrap().unwrap().operation, "unknown");
    }
}
