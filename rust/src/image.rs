//! 터미널에 사진을 그린다. 지원하는 터미널에서만, 상세의 미리보기(p)와 사진 보기 화면(P)에서만 쓴다.
//!   iterm: iTerm2 inline image (OSC 1337). iTerm2·WezTerm, xterm.js image addon 을 켠 터미널(Orca 등)
//!   kitty: kitty graphics protocol. kitty·Ghostty
//! TL_IMAGE=iterm|kitty|none 으로 강제할 수 있다.
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use base64::Engine;

use crate::app::ImageSpot;
use crate::tweet::Media;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProtocol {
    Iterm,
    Kitty,
    None,
}

pub fn detect_image_protocol(env: impl Fn(&str) -> Option<String>) -> ImageProtocol {
    match env("TL_IMAGE").as_deref() {
        Some("iterm") => return ImageProtocol::Iterm,
        Some("kitty") => return ImageProtocol::Kitty,
        Some("none") => return ImageProtocol::None,
        _ => {}
    }
    let program = env("TERM_PROGRAM").unwrap_or_default();
    let term = env("TERM").unwrap_or_default();
    if env("KITTY_WINDOW_ID").is_some() || program == "ghostty" || term == "xterm-kitty" || term == "xterm-ghostty" {
        return ImageProtocol::Kitty;
    }
    if program == "iTerm.app" || program == "WezTerm" || env("ORCA_APP_VERSION").is_some() {
        return ImageProtocol::Iterm;
    }
    ImageProtocol::None
}

/// 터미널 칸은 대략 세로가 가로의 2배라서, 이미지 비율을 유지하며 max_cols x max_rows 안에 맞춘다
pub fn fit_cells(width: Option<i64>, height: Option<i64>, max_cols: u16, max_rows: u16) -> (u16, u16) {
    let (Some(w), Some(h)) = (width.filter(|&w| w > 0), height.filter(|&h| h > 0)) else {
        return (max_cols, max_rows);
    };
    let aspect = h as f64 / w as f64 / 2.0; // 칸 단위 세로/가로
    let mut cols = max_cols as f64;
    let mut rows = (cols * aspect).round();
    if rows > max_rows as f64 {
        rows = max_rows as f64;
        cols = (rows / aspect).round().max(1.0);
    }
    (cols.max(1.0) as u16, rows.max(1.0) as u16)
}

/// pbs.twimg.com 은 format·name 파라미터로 형식과 크기를 고를 수 있다. kitty 는 PNG 만 받는다.
/// medium: 긴 변 1200px (사진 화면), 240x240: 비율 유지하며 240px 안에 맞춘 미리보기 (상세 화면, 10KB 안팎).
/// (thumb 은 정사각형으로 잘리고, 동영상 썸네일에서는 404 라 쓰지 않는다)
pub fn image_url(m: &Media, protocol: ImageProtocol, size: &str) -> String {
    let base = m.url.split(['?', '#']).next().unwrap_or_default();
    let path_start = base.find("://").map_or(0, |i| i + 3);
    let base = match base.rfind('.') {
        Some(dot)
            if dot > path_start
                && !base[dot..].contains('/')
                && ["jpg", "jpeg", "png", "webp"].contains(&base[dot + 1..].to_ascii_lowercase().as_str()) =>
        {
            &base[..dot]
        }
        _ => base,
    };
    let format = if protocol == ImageProtocol::Kitty { "png" } else { "jpg" };
    format!("{base}?format={format}&name={size}")
}

const KITTY_CHUNK: usize = 4096;

fn kitty_chunks(b64: &str, first: &str) -> String {
    let mut out = String::new();
    let chunks: Vec<&[u8]> = b64.as_bytes().chunks(KITTY_CHUNK).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let more = u8::from(i + 1 < chunks.len());
        let head = if i == 0 { format!("{first},m={more}") } else { format!("m={more}") };
        out.push_str(&format!("\x1b_G{head};{}\x1b\\", std::str::from_utf8(chunk).unwrap_or_default()));
    }
    out
}

/// 현재 커서 위치에 cols x rows 칸 크기로 이미지를 그리는 이스케이프 시퀀스
pub fn encode_image(data: &[u8], protocol: ImageProtocol, cols: u16, rows: u16) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    match protocol {
        ImageProtocol::Iterm => format!(
            "\x1b]1337;File=inline=1;size={};width={cols};height={rows};preserveAspectRatio=1:{b64}\x07",
            data.len()
        ),
        ImageProtocol::Kitty => kitty_chunks(&b64, &format!("a=T,f=100,q=2,c={cols},r={rows}")),
        ImageProtocol::None => String::new(),
    }
}

/// kitty: 이미지를 id 로 한 번만 보내 두고(화면에는 안 그림), 이후에는 kitty_place 로 위치만 지정해서 그린다
pub fn kitty_transmit(data: &[u8], id: u32) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    kitty_chunks(&b64, &format!("a=t,f=100,i={id},q=2"))
}

/// 현재 커서 위치에 보내 둔 이미지를 그린다. 커서는 움직이지 않는다(C=1)
pub fn kitty_place(id: u32, cols: u16, rows: u16) -> String {
    format!("\x1b_Ga=p,i={id},c={cols},r={rows},C=1,q=2\x1b\\")
}

/// 그려 둔 이미지를 화면에서 지운다. kitty 는 보내 둔 데이터는 남기고 화면에 그린 것만 지운다.
/// iterm 방식은 글자를 덮어쓰면 지워진다
pub fn clear_images(protocol: ImageProtocol) -> &'static str {
    if protocol == ImageProtocol::Kitty { "\x1b_Ga=d,d=a,q=2\x1b\\" } else { "" }
}

const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// X 이미지 CDN 주소인지 (응답에 들어 있던 URL 이라도 다른 곳이면 받지 않는다)
pub fn is_image_cdn(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or_default().to_ascii_lowercase();
    host == "twimg.com" || host.ends_with(".twimg.com")
}

/// 공개 CDN(pbs.twimg.com) 이미지를 받는다. macOS 에 들어 있는 curl 을 쓴다 (x.com 이 아니라 쿠키 없이 받는다)
pub async fn fetch_image(url: &str) -> Result<Vec<u8>, String> {
    if !is_image_cdn(url) {
        return Err("unexpected image host".into());
    }
    let output = tokio::process::Command::new("/usr/bin/curl")
        .args(["--silent", "--show-error", "--fail", "--proto", "=https"])
        .args(["--max-time", &FETCH_TIMEOUT.as_secs().to_string()])
        .args(["--max-filesize", &MAX_IMAGE_BYTES.to_string()])
        .arg("--")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        let message = message.trim().trim_start_matches("curl: ");
        return Err(if message.is_empty() { "download failed".into() } else { message.to_owned() });
    }
    if output.stdout.len() > MAX_IMAGE_BYTES {
        return Err("image too large".into());
    }
    Ok(output.stdout)
}

/// 화면이 바뀐 뒤 이만큼 그대로면 이미지를 그린다 (스크롤하는 동안 매번 받지 않게)
pub const PAINT_DEBOUNCE: Duration = Duration::from_millis(150);

/// 글자 화면 위에 이미지를 얹는다. 터미널에 쓸 이스케이프만 돌려주고, 쓰기·받아 오기는 부르는 쪽이 한다.
/// 화면 그리기(ratatui)는 바뀐 칸만 다시 쓰므로, 이미지 자리가 바뀌면 화면을 통째로 지우고 다시 그려야 한다
/// (iterm 방식 이미지는 위에 글자를 덮어써야 지워진다)
pub struct Painter {
    protocol: ImageProtocol,
    cache: HashMap<String, Vec<u8>>,
    loading: HashSet<String>,
    /// kitty: 한 번 보낸 이미지의 id
    kitty_ids: HashMap<String, u32>,
    /// 지금 화면에 그려져 있는 이미지
    shown: Vec<ImageSpot>,
    /// 지금 화면에 있어야 할 이미지
    wanted: Vec<ImageSpot>,
    /// 이때 wanted 를 그린다
    pub due: Option<Instant>,
}

impl Painter {
    pub fn new(protocol: ImageProtocol) -> Self {
        Painter {
            protocol,
            cache: HashMap::new(),
            loading: HashSet::new(),
            kitty_ids: HashMap::new(),
            shown: vec![],
            wanted: vec![],
            due: None,
        }
    }

    /// 화면을 그리기 직전에. 그려 둔 이미지를 지워야 하면 true 와 그 이스케이프 (부르는 쪽이 화면을 통째로 다시 그린다).
    /// resized: 터미널 크기가 바뀌어 화면이 이미 지워졌다
    pub fn before_draw(&mut self, spots: &[ImageSpot], resized: bool, now: Instant) -> Option<&'static str> {
        if resized {
            self.shown.clear();
            self.wanted.clear();
        }
        if spots == self.wanted.as_slice() {
            return None;
        }
        let clear = !self.shown.is_empty();
        self.shown.clear();
        self.wanted = spots.to_vec();
        self.due = (!spots.is_empty()).then(|| now + PAINT_DEBOUNCE);
        clear.then(|| clear_images(self.protocol))
    }

    fn escape(&mut self, spot: &ImageSpot) -> Option<String> {
        let data = self.cache.get(&spot.url)?;
        let image = match self.protocol {
            // kitty 는 처음 한 번만 데이터를 보내고 이후에는 위치만 지정한다
            ImageProtocol::Kitty => {
                let next = self.kitty_ids.len() as u32 + 1;
                let mut out = String::new();
                let id = *self.kitty_ids.entry(spot.url.clone()).or_insert_with(|| {
                    out = kitty_transmit(data, next);
                    next
                });
                out + &kitty_place(id, spot.cols, spot.rows)
            }
            protocol => encode_image(data, protocol, spot.cols, spot.rows),
        };
        // 줄 맨 앞에서 시작하는 이미지(사진 화면)는 그 줄의 안내 글자(loading image…)를 지운다
        let erase = if spot.col == 0 { "\x1b[2K" } else { "" };
        Some(format!("\x1b[s\x1b[{};{}H{erase}{image}\x1b[u", spot.row + 1, spot.col + 1))
    }

    fn draw_ready(&mut self) -> String {
        let mut out = String::new();
        for spot in self.wanted.clone() {
            if self.shown.contains(&spot) {
                continue;
            }
            if let Some(escape) = self.escape(&spot) {
                out.push_str(&escape);
                self.shown.push(spot);
            }
        }
        out
    }

    /// due 가 되면: 받아 둔 이미지는 그리고, 아직 없는 것은 받아 올 주소로 돌려준다
    pub fn paint_due(&mut self) -> (String, Vec<String>) {
        self.due = None;
        let mut fetch = vec![];
        for spot in &self.wanted {
            if !self.cache.contains_key(&spot.url) && self.loading.insert(spot.url.clone()) {
                fetch.push(spot.url.clone());
            }
        }
        (self.draw_ready(), fetch)
    }

    /// 받아 왔을 때: 아직 그 화면이면 그린다. 알려야 할 실패면 그 메시지
    pub fn loaded(&mut self, url: &str, result: Result<Vec<u8>, String>) -> (String, Option<String>) {
        self.loading.remove(url);
        match result {
            Ok(data) => {
                self.cache.insert(url.to_owned(), data);
                // 화면이 아직 머무는 중(due 가 남음)이면 due 때 그린다
                (if self.due.is_none() { self.draw_ready() } else { String::new() }, None)
            }
            Err(e) => {
                let report = self.wanted.iter().any(|s| s.url == url && s.report_errors);
                (String::new(), report.then(|| format!("image: {e}")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweet::MediaType;

    fn spot(url: &str, row: u16, col: u16) -> ImageSpot {
        ImageSpot { url: url.into(), row, col, cols: 10, rows: 4, report_errors: col == 0 }
    }

    #[test]
    fn painter_fetches_then_draws_and_clears_when_spots_change() {
        let mut p = Painter::new(ImageProtocol::Kitty);
        let now = Instant::now();
        let spots = [spot("https://pbs.twimg.com/a", 3, 4)];
        assert_eq!(p.before_draw(&spots, false, now), None);
        assert_eq!(p.due, Some(now + PAINT_DEBOUNCE));
        let (out, fetch) = p.paint_due();
        assert_eq!((out.as_str(), fetch.as_slice()), ("", ["https://pbs.twimg.com/a".to_owned()].as_slice()));
        // 받는 중에 다시 due 가 와도 또 받지 않는다
        assert!(p.paint_due().1.is_empty());
        let (out, report) = p.loaded("https://pbs.twimg.com/a", Ok(vec![1, 2, 3]));
        assert!(out.starts_with("\x1b[s\x1b[4;5H\x1b_Ga=t,f=100,i=1"), "{out:?}");
        assert!(out.ends_with("\x1b_Ga=p,i=1,c=10,r=4,C=1,q=2\x1b\\\x1b[u"), "{out:?}");
        assert_eq!(report, None);
        // 같은 화면을 다시 그릴 때는 아무것도 하지 않는다
        assert_eq!(p.before_draw(&spots, false, now), None);
        assert_eq!(p.due, None);
        // 스크롤로 자리가 바뀌면 지우고, 다시 그릴 때는 받아 둔 것을 쓴다 (kitty 는 위치만)
        let moved = [spot("https://pbs.twimg.com/a", 1, 4)];
        assert_eq!(p.before_draw(&moved, false, now), Some("\x1b_Ga=d,d=a,q=2\x1b\\"));
        let (out, fetch) = p.paint_due();
        assert!(fetch.is_empty());
        assert_eq!(out, "\x1b[s\x1b[2;5H\x1b_Ga=p,i=1,c=10,r=4,C=1,q=2\x1b\\\x1b[u");
        // 이미지 없는 화면으로 가면 지운다
        assert!(p.before_draw(&[], false, now).is_some());
        assert_eq!(p.due, None);
    }

    #[test]
    fn painter_reports_only_photo_failures_and_skips_stale_screens() {
        let mut p = Painter::new(ImageProtocol::Iterm);
        let now = Instant::now();
        p.before_draw(&[spot("https://pbs.twimg.com/thumb", 2, 4)], false, now);
        p.paint_due();
        assert_eq!(p.loaded("https://pbs.twimg.com/thumb", Err("404".into())), (String::new(), None));
        p.before_draw(&[spot("https://pbs.twimg.com/photo", 0, 0)], false, now);
        p.paint_due();
        // 다른 화면으로 간 뒤 도착하면 그리지 않는다
        p.before_draw(&[], false, now);
        assert_eq!(p.loaded("https://pbs.twimg.com/photo", Ok(vec![1])).0, "");
        p.before_draw(&[spot("https://pbs.twimg.com/other", 0, 0)], false, now);
        p.paint_due();
        let (_, report) = p.loaded("https://pbs.twimg.com/other", Err("timed out".into()));
        assert_eq!(report.as_deref(), Some("image: timed out"));
    }

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn detects_protocol() {
        assert_eq!(detect_image_protocol(env(&[("TERM_PROGRAM", "iTerm.app")])), ImageProtocol::Iterm);
        assert_eq!(detect_image_protocol(env(&[("TERM_PROGRAM", "ghostty")])), ImageProtocol::Kitty);
        assert_eq!(detect_image_protocol(env(&[("KITTY_WINDOW_ID", "1")])), ImageProtocol::Kitty);
        assert_eq!(detect_image_protocol(env(&[("ORCA_APP_VERSION", "1")])), ImageProtocol::Iterm);
        assert_eq!(detect_image_protocol(env(&[("TERM_PROGRAM", "Apple_Terminal")])), ImageProtocol::None);
        let forced = [("TERM_PROGRAM", "iTerm.app"), ("TL_IMAGE", "none")];
        assert_eq!(detect_image_protocol(env(&forced)), ImageProtocol::None);
    }

    #[test]
    fn fits_cells_keeping_aspect() {
        assert_eq!(fit_cells(None, None, 24, 8), (24, 8));
        // 가로로 긴 사진: 가로를 다 쓴다
        assert_eq!(fit_cells(Some(1200), Some(600), 24, 8), (24, 6));
        // 세로로 긴 사진: 세로에 맞춘다
        assert_eq!(fit_cells(Some(600), Some(1200), 24, 8), (8, 8));
    }

    #[test]
    fn builds_image_urls() {
        let m = Media {
            kind: MediaType::Photo,
            url: "https://pbs.twimg.com/media/AbC.jpg".into(),
            link: String::new(),
            width: None,
            height: None,
        };
        assert_eq!(
            image_url(&m, ImageProtocol::Iterm, "medium"),
            "https://pbs.twimg.com/media/AbC?format=jpg&name=medium"
        );
        assert_eq!(
            image_url(&m, ImageProtocol::Kitty, "240x240"),
            "https://pbs.twimg.com/media/AbC?format=png&name=240x240"
        );
        let m = Media { url: "https://pbs.twimg.com/ext_tw_video_thumb/1/pu/img/x?format=jpg".into(), ..m };
        assert_eq!(
            image_url(&m, ImageProtocol::Iterm, "medium"),
            "https://pbs.twimg.com/ext_tw_video_thumb/1/pu/img/x?format=jpg&name=medium"
        );
    }

    #[test]
    fn only_x_image_cdn() {
        assert!(is_image_cdn("https://pbs.twimg.com/media/a?format=jpg"));
        assert!(!is_image_cdn("http://pbs.twimg.com/media/a"));
        assert!(!is_image_cdn("https://evil.com/twimg.com"));
        assert!(!is_image_cdn("https://pbs.twimg.com.evil.com/a"));
        assert!(!is_image_cdn("https://faketwimg.com/a"));
    }

    #[test]
    fn kitty_sends_in_chunks() {
        let data = vec![0u8; 5000]; // base64 로 6668 글자 → 두 조각
        let out = encode_image(&data, ImageProtocol::Kitty, 10, 5);
        assert_eq!(out.matches("\x1b_G").count(), 2);
        assert!(out.starts_with("\x1b_Ga=T,f=100,q=2,c=10,r=5,m=1;"));
        assert!(out.contains("\x1b_Gm=0;"));
        assert!(kitty_transmit(&data, 3).starts_with("\x1b_Ga=t,f=100,i=3,q=2,m=1;"));
        assert_eq!(kitty_place(3, 10, 5), "\x1b_Ga=p,i=3,c=10,r=5,C=1,q=2\x1b\\");
    }
}
