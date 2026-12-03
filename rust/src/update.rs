//! lurkx update: GitHub Releases 의 최신 실행 파일을 받아 지금 실행 파일을 바꾼다.
//! 사용자가 이 명령을 실행할 때만 GitHub 에 요청한다 (실행할 때마다 새 버전을 확인하지 않는다).
//! macOS 에 들어 있는 curl 로 받는다. curl 로 받은 파일에는 격리 표시가 붙지 않아 Gatekeeper 에 막히지 않는다
//! (install.sh 와 같은 이유).
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const RELEASES_URL: &str = "https://github.com/sukjuhong/lurkx/releases";
const TAG_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// 실행 파일 이름에 붙는 대상 (install.sh·릴리스 워크플로와 같은 이름)
pub fn target_of(arch: &str) -> Result<&'static str, String> {
    match arch {
        "aarch64" | "arm64" => Ok("aarch64-apple-darwin"),
        "x86_64" | "x64" => Ok("x86_64-apple-darwin"),
        _ => Err(format!("unsupported CPU: {arch}")),
    }
}

fn parts(v: &str) -> [u64; 3] {
    let mut out = [0; 3];
    for (slot, p) in out.iter_mut().zip(v.trim_start_matches('v').split('.')) {
        *slot = p.parse().unwrap_or(0);
    }
    out
}

/// "1.2.3" 끼리 비교 (앞의 v 는 무시)
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    parts(a).cmp(&parts(b))
}

/// `<sha256>  <파일 이름>` (shasum 출력 모양) 에서 해시만
pub fn parse_checksum(text: &str) -> Result<String, String> {
    let hash = text.split_whitespace().next().unwrap_or_default();
    if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        Ok(hash.to_owned())
    } else {
        Err("invalid checksum file".into())
    }
}

async fn curl(args: &[&str], timeout: Duration) -> Result<Vec<u8>, String> {
    let output = tokio::process::Command::new("/usr/bin/curl")
        .args(["--silent", "--show-error", "--max-time", &timeout.as_secs().to_string()])
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(message.trim().trim_start_matches("curl: ").to_owned());
    }
    Ok(output.stdout)
}

/// releases/latest 는 최신 태그 페이지(…/releases/tag/v1.2.3)로 보낸다. 그 태그
pub async fn latest_tag(releases_url: &str) -> Result<String, String> {
    let url = format!("{releases_url}/latest");
    let location = curl(&["--output", "/dev/null", "--write-out", "%{redirect_url}", "--", &url], TAG_TIMEOUT).await?;
    let location = String::from_utf8_lossy(&location);
    location
        .split_once("/tag/")
        .map(|(_, tag)| tag)
        .filter(|tag| !tag.is_empty() && !tag.contains(['/', '?', '#']))
        .map(str::to_owned)
        .ok_or_else(|| "no release found".into())
}

async fn download(url: &str) -> Result<Vec<u8>, String> {
    curl(&["--fail", "--location", "--", url], DOWNLOAD_TIMEOUT)
        .await
        .map_err(|e| format!("download failed: {url} ({e})"))
}

pub struct UpdateOptions {
    /// 바꿀 실행 파일
    pub exec_path: PathBuf,
    pub current: String,
    pub releases_url: String,
    pub arch: String,
}

impl UpdateOptions {
    /// 지금 실행 중인 파일. LURKX_RELEASES_URL: 포크의 릴리스를 쓰거나 확인할 때
    pub fn from_env() -> Result<Self, String> {
        let exe = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| e.to_string())?;
        // cargo 로 빌드한 개발용 파일은 바꾸지 않는다
        if exe.components().any(|c| c.as_os_str() == "target") {
            return Err("update works for the installed executable. From source, run: git pull && cargo build".into());
        }
        Ok(UpdateOptions {
            exec_path: exe,
            current: env!("CARGO_PKG_VERSION").into(),
            releases_url: std::env::var("LURKX_RELEASES_URL").unwrap_or_else(|_| RELEASES_URL.into()),
            arch: std::env::consts::ARCH.into(),
        })
    }
}

/// 같은 폴더에 쓴 뒤 이름을 바꿔 한 번에 교체한다. 중간에 실패해도 기존 실행 파일은 그대로 남는다
fn replace(exec_path: &Path, binary: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut temp = exec_path.as_os_str().to_owned();
    temp.push(".new");
    let temp = PathBuf::from(temp);
    let result = std::fs::write(&temp, binary)
        .and_then(|()| std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755)))
        .and_then(|()| std::fs::rename(&temp, exec_path));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot replace {}: {e}", exec_path.display()));
    }
    Ok(())
}

/// 새 버전이 있으면 받아서 바꾼다. 바꿨으면 새 버전, 이미 최신이면 None
pub async fn update(options: &UpdateOptions, log: impl Fn(&str)) -> Result<Option<String>, String> {
    let target = target_of(&options.arch)?;
    let tag = latest_tag(&options.releases_url).await?;
    if compare_versions(&tag, &options.current).is_le() {
        log(&format!("lurkx {} is up to date", options.current));
        return Ok(None);
    }
    let asset = format!("{}/download/{tag}/lurkx-{target}", options.releases_url);
    log(&format!("downloading lurkx {tag} ({target})"));
    let checksum_url = format!("{asset}.sha256");
    let (binary, checksum) = tokio::try_join!(download(&asset), download(&checksum_url))?;
    let expected = parse_checksum(&String::from_utf8_lossy(&checksum))?;
    let actual: String = Sha256::digest(&binary).iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        return Err(format!("checksum mismatch (expected {expected}, got {actual})"));
    }
    replace(&options.exec_path, &binary)?;
    let version = tag.trim_start_matches('v').to_owned();
    log(&format!("updated {}: {} → {version}", options.exec_path.display(), options.current));
    Ok(Some(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn versions_targets_and_checksums() {
        assert_eq!(compare_versions("v1.0.1", "1.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("v1.0.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.9.0", "1.0.0"), Ordering::Less);
        assert_eq!(target_of("aarch64"), Ok("aarch64-apple-darwin"));
        assert_eq!(target_of("x86_64"), Ok("x86_64-apple-darwin"));
        assert!(target_of("x86").is_err());
        let hash = "a".repeat(64);
        assert_eq!(parse_checksum(&format!("{hash}  lurkx-aarch64-apple-darwin\n")), Ok(hash));
        assert!(parse_checksum("not a hash").is_err());
    }

    /// releases/latest → tag 로 보내고, download/<tag>/<파일> 을 주는 가짜 GitHub (네트워크 없음)
    async fn fake_releases(tag: &'static str, files: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else { return };
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or_default().to_owned();
                let response = if path == "/releases/latest" {
                    let location = format!("https://github.com/sukjuhong/lurkx/releases/tag/{tag}");
                    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n").into_bytes()
                } else {
                    let name = path.replace(&format!("/releases/download/{tag}/"), "");
                    match files.get(&name) {
                        Some(body) => {
                            let mut r =
                                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
                            r.extend_from_slice(body);
                            r
                        }
                        None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
                    }
                };
                let _ = s.write_all(&response).await;
            }
        });
        url
    }

    fn installed(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lurkx-update-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lurkx");
        std::fs::write(&path, "old binary").unwrap();
        path
    }

    fn options(exec_path: &Path, url: String, arch: &str) -> UpdateOptions {
        UpdateOptions { exec_path: exec_path.into(), current: "1.0.0".into(), releases_url: url, arch: arch.into() }
    }

    #[tokio::test]
    async fn downloads_checks_and_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let binary = b"new binary".to_vec();
        let sum: String = Sha256::digest(&binary).iter().map(|b| format!("{b:02x}")).collect();
        let files = HashMap::from([
            ("lurkx-aarch64-apple-darwin".to_owned(), binary),
            (
                "lurkx-aarch64-apple-darwin.sha256".to_owned(),
                format!("{sum}  lurkx-aarch64-apple-darwin\n").into_bytes(),
            ),
        ]);
        let url = fake_releases("v1.2.0", files).await;
        let path = installed("ok");
        let got = update(&options(&path, url, "aarch64"), |_| {}).await;
        assert_eq!(got, Ok(Some("1.2.0".into())));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new binary");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(!path.with_file_name("lurkx.new").exists());
    }

    #[tokio::test]
    async fn up_to_date_or_bad_checksum_keeps_old_file() {
        let path = installed("keep");
        let url = fake_releases("v1.0.0", HashMap::new()).await;
        assert_eq!(update(&options(&path, url, "aarch64"), |_| {}).await, Ok(None));

        let files = HashMap::from([
            ("lurkx-x86_64-apple-darwin".to_owned(), b"tampered".to_vec()),
            ("lurkx-x86_64-apple-darwin.sha256".to_owned(), format!("{}  x\n", "0".repeat(64)).into_bytes()),
        ]);
        let url = fake_releases("v2.0.0", files).await;
        let error = update(&options(&path, url, "x86_64"), |_| {}).await.unwrap_err();
        assert!(error.contains("checksum mismatch"), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old binary");
        assert!(!path.with_file_name("lurkx.new").exists());
    }

    #[tokio::test]
    async fn missing_asset_fails() {
        let path = installed("missing");
        let url = fake_releases("v1.1.0", HashMap::new()).await;
        let error = update(&options(&path, url, "aarch64"), |_| {}).await.unwrap_err();
        assert!(error.contains("download failed"), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old binary");
    }
}
