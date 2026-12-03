//! Chrome DevTools Protocol 연결. Playwright 처럼 포트 대신 파이프(--remote-debugging-pipe)를 쓴다:
//! 포트를 열면 같은 컴퓨터의 다른 프로그램도 로그인된 브라우저를 조종할 수 있다.
//! Chrome 은 fd 3 에서 명령을 읽고 fd 4 로 응답·이벤트를 쓴다. 메시지는 JSON 이고 NUL 문자로 끝난다.
use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe;
use tokio::sync::{mpsc, oneshot};

/// 응답이 이만큼 안 오면 실패로 본다 (Chrome 이 멈췄거나 닫힘)
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct CdpEvent {
    /// 페이지에 붙은 세션 (브라우저 자체 이벤트면 None)
    pub session: Option<String>,
    pub method: String,
    pub params: Value,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct Cdp {
    out: mpsc::UnboundedSender<String>,
    next_id: AtomicU64,
    pending: Pending,
}

/// 자식 프로세스에 넘길 파이프 두 개. child_* 는 자식의 fd 3·4 가 되고, 우리 쪽 끝은 Cdp 가 쓴다
pub struct Pipes {
    /// 자식이 읽는 쪽 (fd 3)
    pub child_read: OwnedFd,
    /// 자식이 쓰는 쪽 (fd 4)
    pub child_write: OwnedFd,
    ours_write: OwnedFd,
    ours_read: OwnedFd,
}

fn cvt(r: libc::c_int) -> std::io::Result<libc::c_int> {
    if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(r) }
}

/// 3·4 번과 겹치지 않는 높은 번호로 옮기고, exec 할 때 닫히게(CLOEXEC) 한다
fn high_fd(fd: RawFd) -> std::io::Result<OwnedFd> {
    let moved = cvt(unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) })?;
    unsafe { libc::close(fd) };
    Ok(unsafe { OwnedFd::from_raw_fd(moved) })
}

fn pipe_pair() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    cvt(unsafe { libc::pipe(fds.as_mut_ptr()) })?;
    Ok((high_fd(fds[0])?, high_fd(fds[1])?))
}

impl Pipes {
    pub fn new() -> std::io::Result<Self> {
        let (child_read, ours_write) = pipe_pair()?;
        let (ours_read, child_write) = pipe_pair()?;
        Ok(Pipes { child_read, child_write, ours_write, ours_read })
    }

    /// 자식 프로세스에서 exec 직전에 부른다: 파이프를 fd 3·4 로 (dup2 는 CLOEXEC 를 지운다)
    pub fn install_in_child(read: RawFd, write: RawFd) -> std::io::Result<()> {
        cvt(unsafe { libc::dup2(read, 3) })?;
        cvt(unsafe { libc::dup2(write, 4) })?;
        Ok(())
    }

    pub fn child_fds(&self) -> (RawFd, RawFd) {
        (self.child_read.as_raw_fd(), self.child_write.as_raw_fd())
    }
}

fn nonblocking(fd: &OwnedFd) -> std::io::Result<()> {
    let flags = cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) })?;
    cvt(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) })?;
    Ok(())
}

impl Cdp {
    /// 자식이 뜬 뒤 부른다. 자식 쪽 끝은 여기서 닫는다 (안 닫으면 Chrome 이 끝나도 EOF 가 오지 않는다)
    pub fn connect(pipes: Pipes) -> std::io::Result<(Arc<Cdp>, mpsc::UnboundedReceiver<CdpEvent>)> {
        let Pipes { child_read, child_write, ours_write, ours_read } = pipes;
        drop((child_read, child_write));
        nonblocking(&ours_write)?;
        nonblocking(&ours_read)?;
        let mut writer = pipe::Sender::from_owned_fd(ours_write)?;
        let mut reader = pipe::Receiver::from_owned_fd(ours_read)?;
        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();
        let (events, events_rx) = mpsc::unbounded_channel();
        let pending: Pending = Arc::default();

        tokio::spawn(async move {
            while let Some(message) = out_rx.recv().await {
                let mut bytes = message.into_bytes();
                bytes.push(0);
                if writer.write_all(&bytes).await.is_err() {
                    return;
                }
            }
        });

        let reader_pending = pending.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let n = match reader.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf.extend_from_slice(&chunk[..n]);
                while let Some(end) = buf.iter().position(|&b| b == 0) {
                    let message: Vec<u8> = buf.drain(..=end).collect();
                    let Ok(value) = serde_json::from_slice::<Value>(&message[..message.len() - 1]) else { continue };
                    dispatch(value, &reader_pending, &events);
                }
            }
            // Chrome 이 닫혔다: 기다리던 호출을 모두 실패로
            for (_, tx) in reader_pending.lock().expect("pending").drain() {
                let _ = tx.send(Err("browser closed".into()));
            }
        });

        Ok((Arc::new(Cdp { out, next_id: AtomicU64::new(1), pending }), events_rx))
    }

    /// 명령을 보내고 결과를 기다린다. session 이 있으면 그 페이지에, 없으면 브라우저에
    pub async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            message["sessionId"] = s.into();
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending").insert(id, tx);
        if self.out.send(message.to_string()).is_err() {
            self.pending.lock().expect("pending").remove(&id);
            return Err("browser closed".into());
        }
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(result)) => result.map_err(|e| format!("{method}: {e}")),
            Ok(Err(_)) => Err("browser closed".into()),
            Err(_) => {
                self.pending.lock().expect("pending").remove(&id);
                Err(format!("{method}: no answer from the browser"))
            }
        }
    }
}

fn dispatch(value: Value, pending: &Pending, events: &mpsc::UnboundedSender<CdpEvent>) {
    let session = value.get("sessionId").and_then(Value::as_str).map(str::to_owned);
    if let Some(id) = value.get("id").and_then(Value::as_u64) {
        let Some(tx) = pending.lock().expect("pending").remove(&id) else { return };
        let result = match value.get("error") {
            Some(e) => Err(e.get("message").and_then(Value::as_str).unwrap_or("error").to_owned()),
            None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = tx.send(result);
        return;
    }
    if let Some(method) = value.get("method").and_then(Value::as_str) {
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let _ = events.send(CdpEvent { session, method: method.to_owned(), params });
    }
}
