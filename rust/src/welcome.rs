//! 첫 실행 안내: 계정 잠김 위험과 기본 키. 확인(Enter)하면 기록을 남겨 다음부터 보이지 않는다.
//! 옆에서 봐도 눈에 띄지 않게 도움말(help.rs)처럼 man 페이지 모양으로 그린다.
use std::path::Path;

use crate::width::{display_width, wrap};

const SEEN_FILE: &str = "welcome-seen";

pub fn welcome_seen(dir: &Path) -> bool {
    dir.join(SEEN_FILE).exists()
}

/// 기록하지 못해도(권한 등) 실행은 이어간다. 다음 실행에 안내가 한 번 더 나올 뿐이다
pub fn mark_welcome_seen(dir: &Path) {
    let _ = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(dir.join(SEEN_FILE), format!("{}\n", chrono::Utc::now().to_rfc3339())));
}

const SECTIONS: &[(&str, &[&str])] = &[
    ("NAME", &["feed-worker — read this once before you start"]),
    (
        "DESCRIPTION",
        &["Opens x.com in a minimized Google Chrome driven by automation and shows your timeline here as log lines."],
    ),
    (
        "RISK",
        &["Reading x.com through an automated browser is a gray area under its terms of service. \
           The chance of the account being locked is low, but not zero."],
    ),
    (
        "READ ONLY",
        &[
            "Never likes, follows, posts or sends messages. Requests go out only when you move (scroll, open, refresh), one at a time, at human speed.",
            "Only the screen is disguised. Traffic to x.com is still visible to your network as usual.",
        ],
    ),
];

const KEYS: [(&str, &str); 5] = [
    ("j / k", "next / previous tweet"),
    ("Enter", "open detail"),
    ("b", "boss key: fake server log (press again to come back)"),
    ("?", "all keys"),
    ("q", "back / quit"),
];

const INDENT: &str = "       ";
const KEY_WIDTH: usize = 10;

/// man 페이지 모양의 안내 줄. 대문자로 시작하는 줄이 섹션 제목이다
pub fn welcome_view(width: usize) -> Vec<String> {
    let text_width = 20.max(width.saturating_sub(INDENT.len()));
    let header = "FEED-WORKER(7)";
    let center = "Miscellaneous Information Manual";
    let gap = (width as i64 - (header.len() * 2 + center.len()) as i64) / 2;
    // 좁은 화면에서는 가운데 제목을 뺀다
    let mut lines = vec![if gap >= 1 {
        let g = " ".repeat(gap as usize);
        format!("{header}{g}{center}{g}{header}")
    } else {
        header.to_owned()
    }];
    let indent = |ls: Vec<String>| ls.into_iter().map(|l| format!("{INDENT}{l}")).collect::<Vec<_>>();
    for (title, paragraphs) in SECTIONS {
        lines.extend([String::new(), (*title).to_owned()]);
        for (i, p) in paragraphs.iter().enumerate() {
            if i > 0 {
                lines.push(String::new());
            }
            lines.extend(indent(wrap(p, text_width)));
        }
    }
    lines.extend([String::new(), "KEYS".into()]);
    let desc_width = 20.max(width.saturating_sub(INDENT.len() + KEY_WIDTH));
    for (key, description) in KEYS {
        let wrapped = wrap(description, desc_width);
        let pad = " ".repeat(1.max(KEY_WIDTH.saturating_sub(display_width(key))));
        lines.push(format!("{INDENT}{key}{pad}{}", wrapped[0]));
        lines.extend(wrapped[1..].iter().map(|l| format!("{INDENT}{}{l}", " ".repeat(KEY_WIDTH))));
    }
    lines.push(String::new());
    lines.extend(indent(wrap("Press Enter to continue. This page is shown only once. q to quit.", text_width)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_to_width_with_risk_read_only_keys() {
        for width in [40, 80, 160] {
            let lines = welcome_view(width);
            for l in &lines {
                assert!(display_width(l) <= width, "{width}: {l}");
            }
            for title in ["RISK", "READ ONLY", "KEYS"] {
                assert!(lines.iter().any(|l| l == title), "{title}");
            }
            let text = lines.join("\n");
            assert!(text.contains("locked") && text.contains("Enter to continue"));
        }
    }

    #[test]
    fn marking_seen_creates_missing_folder() {
        let dir = std::env::temp_dir().join(format!("lurkx-test-{}", std::process::id())).join("nested");
        assert!(!welcome_seen(&dir));
        mark_welcome_seen(&dir);
        assert!(welcome_seen(&dir));
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
