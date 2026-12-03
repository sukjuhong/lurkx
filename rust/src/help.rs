//! ? 도움말. 키 목록은 여기 한 곳에서 관리한다 (README 의 키 표도 이 내용과 맞춘다).
//! 화면은 man 페이지처럼 보이게 그린다.
use std::collections::BTreeMap;

use crate::width::{display_width, wrap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HelpSection {
    Feed,
    Input,
    Profile,
    Detail,
    Photo,
    Global,
}

pub struct Section {
    pub id: HelpSection,
    pub title: &'static str,
    pub keys: &'static [(&'static str, &'static str)],
}

pub const HELP: &[Section] = &[
    Section {
        id: HelpSection::Feed,
        title: "LIST",
        keys: &[
            ("j / k", "next / previous tweet (also ↓ / ↑, mouse wheel). j at the bottom loads more"),
            ("Ctrl+d / Ctrl+u", "move 5 tweets down / up"),
            ("g / G", "first / last tweet"),
            ("Enter", "open detail"),
            ("f", "switch for-you ↔ following"),
            ("m", "load more (older tweets)"),
            ("r", "refresh (new tweets are added on top)"),
            ("o", "open the selected tweet in the browser"),
            ("/", "search loaded tweets, then n / N for next / previous"),
            ("@", "open someone's tweets: type an id, then Enter"),
            ("q", "quit (back to home when viewing someone's tweets)"),
        ],
    },
    Section {
        id: HelpSection::Input,
        title: "INPUT LINE ( / and @ )",
        keys: &[
            ("Enter", "search / open"),
            ("Backspace", "delete a character; on an empty line, cancel"),
            ("Ctrl+g", "cancel"),
            ("/ then Enter", "clear search highlight"),
        ],
    },
    Section {
        id: HelpSection::Profile,
        title: "SOMEONE'S TWEETS ( @id )",
        keys: &[("j / k, Enter, /, m, r, o", "same as LIST"), ("q", "back to home timeline")],
    },
    Section {
        id: HelpSection::Detail,
        title: "DETAIL",
        keys: &[
            ("j / k", "scroll a line (Ctrl+d / Ctrl+u half page, g / G top / bottom)"),
            ("] / [", "select a reply or in_reply_to tweet (also Tab / Shift+Tab)"),
            ("Enter", "open the selected tweet (follow the thread)"),
            ("u", "open the author's tweets"),
            ("p", "show / hide previews under attachments"),
            ("P", "view attachments full size"),
            ("o", "open in the browser (the selected reply, if any)"),
            ("q", "back one step (to the list from the first detail)"),
        ],
    },
    Section {
        id: HelpSection::Photo,
        title: "ATTACHMENTS ( P )",
        keys: &[("h / l", "previous / next"), ("o", "open in the browser (plays videos)"), ("q", "back to detail")],
    },
    Section {
        id: HelpSection::Global,
        title: "ANYWHERE",
        keys: &[
            ("b / Esc", "boss key: fake server log ↔ back (on the input line, Esc only)"),
            ("click", "select a tweet or reply; click it again (or double-click) to open"),
            (
                "click a hint",
                "hints in the status bar such as q:back or ?:help work as keys; ‹ back at the bottom left goes back",
            ),
            ("mouse back button", "back, like q, if your terminal passes it on. Does nothing on the home list"),
            ("?", "this help (q or ? to close)"),
            ("Ctrl+c", "quit"),
        ],
    },
];

const ENV: [(&str, &str); 2] = [
    ("TL_IDLE_SECONDS", "switch to the boss screen after this many idle seconds (default 60, 0 = off)"),
    ("TL_IMAGE", "force image protocol: iterm | kitty | none"),
];

const INDENT: &str = "       ";
const KEY_WIDTH: usize = 26;

pub struct HelpView {
    pub lines: Vec<String>,
    /// 섹션 제목 줄 위치
    pub sections: BTreeMap<HelpSection, usize>,
}

/// man 페이지 모양의 도움말 줄. 섹션 제목은 굵게 그릴 수 있게 sections 로 찾는다
pub fn help_view(width: usize) -> HelpView {
    let mut lines = Vec::new();
    let mut sections = BTreeMap::new();
    let header = "FEED-WORKER(1)";
    let center = "General Commands Manual";
    let gap = 1.max(width.saturating_sub(header.len() * 2 + center.len()) / 2);
    lines.push(format!("{header}{}{center}{}{header}", " ".repeat(gap), " ".repeat(gap)));
    lines.extend(["".into(), "NAME".into(), format!("{INDENT}feed-worker — tail and inspect worker events")]);
    lines.extend(["".into(), "KEYS".into()]);
    let desc_width = 20.max(width.saturating_sub(INDENT.len() + KEY_WIDTH));
    for s in HELP {
        lines.push(String::new());
        sections.insert(s.id, lines.len());
        lines.push(format!("   {}", s.title));
        for (key, description) in s.keys {
            let wrapped = wrap(description, desc_width);
            let pad = " ".repeat(1.max(KEY_WIDTH.saturating_sub(display_width(key))));
            lines.push(format!("{INDENT}{key}{pad}{}", wrapped[0]));
            lines.extend(wrapped[1..].iter().map(|l| format!("{INDENT}{}{l}", " ".repeat(KEY_WIDTH))));
        }
    }
    lines.extend(["".into(), "ENVIRONMENT".into()]);
    for (name, description) in ENV {
        lines.push(format!("{INDENT}{name}"));
        lines.extend(
            wrap(description, 20.max(width.saturating_sub(INDENT.len() + 4)))
                .iter()
                .map(|l| format!("{INDENT}    {l}")),
        );
    }
    HelpView { lines, sections }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn man_page_shape_all_sections_fit_width() {
        for width in [60, 100] {
            let v = help_view(width);
            assert!(v.lines[0].starts_with("FEED-WORKER(1) ") && v.lines[0].ends_with(" FEED-WORKER(1)"));
            assert!(v.lines[0].contains(" General Commands Manual "));
            assert_eq!(v.sections.len(), HELP.len());
            for s in HELP {
                assert!(v.lines[v.sections[&s.id]].contains(s.title));
            }
            for l in &v.lines {
                assert!(display_width(l) <= width, "{width}: {l}");
            }
        }
    }
}
