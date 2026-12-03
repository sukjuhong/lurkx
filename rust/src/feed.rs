//! 스트림 출력: 받은 타임라인 응답을 파싱·중복 제거해서 로그 줄로 흘려 쓴다.
//! 키 입력을 받지 않는 경우(파이프로 출력할 때)에 쓴다. 터미널에서는 app.rs 가 화면을 그린다.
use std::collections::HashSet;

use serde_json::Value;

use crate::parse::parse_timeline;
use crate::render::{RenderOptions, render_system, render_tweet};

pub struct Feed {
    pub style: bool,
    pub oneline: bool,
    pub width: usize,
    seen: HashSet<String>,
}

/// --dump: 원본 응답 저장. 타임라인·계정 정보가 들어 있다. 커밋 금지(.gitignore 처리됨)
pub fn dump(captured_at: i64, operation: &str, body: &Value) {
    let _ = std::fs::create_dir_all(".dump").and_then(|()| {
        let text = serde_json::to_string_pretty(body).unwrap_or_default();
        std::fs::write(format!(".dump/{captured_at}-{operation}.json"), text)
    });
}

impl Feed {
    pub fn new(style: bool, oneline: bool, width: usize) -> Self {
        Feed { style, oneline, width, seen: HashSet::new() }
    }

    /// 새로 나온 트윗만 오래된 것 → 최신 순으로 (로그처럼). 출력한 줄을 돌려준다
    pub fn ingest(&mut self, body: &Value) -> Vec<String> {
        let mut fresh: Vec<_> = parse_timeline(body)
            .into_iter()
            .filter(|t| self.seen.insert(format!("{}:{}", t.id, t.retweeted_by.as_deref().unwrap_or(""))))
            .collect();
        fresh.sort_by_key(|t| t.created_at);
        let o = RenderOptions { style: self.style, width: self.width, oneline: self.oneline };
        fresh.iter().map(|t| render_tweet(t, &o)).collect()
    }

    pub fn system(&self, message: &str, level: &str) -> String {
        render_system(message, self.style, level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{DemoData, home_body};

    #[test]
    fn oldest_first_without_duplicates() {
        let mut data = DemoData::new(1, || 1_795_780_800_000);
        let body = home_body(data.page("for-you", 5, None));
        let mut feed = Feed::new(false, true, 100);
        let lines = feed.ingest(&body);
        assert_eq!(lines.len(), 5);
        let mut sorted = lines.clone();
        sorted.sort();
        assert_eq!(lines, sorted); // 타임스탬프로 시작하므로 문자열 순서 = 시간 순서
        assert!(lines.iter().all(|l| !l.contains('\x1b') && l.contains("INFO  [feed-worker] @")));
        assert!(feed.ingest(&body).is_empty());
    }
}
