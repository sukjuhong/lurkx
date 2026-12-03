//! 목록 검색 (/ 검색, n/N). 이미 불러온 트윗에서만 찾는다 — x.com 요청 없음.
use crate::render::clean_text;
use crate::tweet::Tweet;

fn fold(s: &str) -> String {
    clean_text(s).to_lowercase()
}

/// 본문·작성자(@아이디, 이름)·인용 트윗에서 대소문자 구분 없이 찾는다
pub fn matches(t: &Tweet, query: &str) -> bool {
    let q = fold(query);
    if q.is_empty() {
        return false;
    }
    let mut fields = vec![
        t.text.clone(),
        format!("@{}", t.author.screen_name),
        t.author.name.clone(),
        t.retweeted_by.as_ref().map_or(String::new(), |by| format!("@{by}")),
    ];
    if let Some(quoted) = &t.quoted {
        fields.extend([quoted.text.clone(), format!("@{}", quoted.screen_name), quoted.name.clone()]);
    }
    fields.iter().any(|f| fold(f).contains(&q))
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub index: usize,
    /// 끝에서 처음으로(또는 반대로) 넘어갔는지
    pub wrapped: bool,
}

/// from 위치부터 dir 방향으로 다음 일치를 찾는다. 끝까지 없으면 반대쪽 끝에서 이어서 찾는다.
/// inclusive 면 from 자신도 후보로 본다 (새 검색은 지금 위치부터, n/N 은 다음 것부터).
pub fn find_match(tweets: &[Tweet], query: &str, from: usize, dir: i64, inclusive: bool) -> Option<Hit> {
    let n = tweets.len() as i64;
    if n == 0 || fold(query).is_empty() {
        return None;
    }
    for step in (if inclusive { 0 } else { 1 })..=n {
        let raw = from as i64 + dir * step;
        let index = raw.rem_euclid(n) as usize;
        if matches(&tweets[index], query) {
            return Some(Hit { index, wrapped: raw < 0 || raw >= n });
        }
    }
    None
}

/// 일치하는 트윗 수와, index 가 그중 몇 번째인지 (1부터)
pub fn match_position(tweets: &[Tweet], query: &str, index: usize) -> (usize, usize) {
    let (mut nth, mut total) = (0, 0);
    for (i, t) in tweets.iter().enumerate() {
        if matches(t, query) {
            total += 1;
            if i <= index {
                nth = total;
            }
        }
    }
    (nth, total)
}

/// 한 줄을 [(조각, 일치 여부)] 로 나눈다 (대소문자 구분 없음). 줄바꿈에 걸친 일치는 표시하지 않는다
pub fn highlight<'a>(line: &'a str, query: &str) -> Vec<(&'a str, bool)> {
    let q = query.to_lowercase();
    let lower = line.to_lowercase();
    // to_lowercase 가 길이를 바꾸는 문자(예: İ)가 있으면 위치가 어긋나므로 표시하지 않는다
    if q.is_empty() || lower.len() != line.len() {
        return vec![(line, false)];
    }
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(found) = lower[i..].find(&q) {
        let at = i + found;
        // 글자마다 소문자 길이가 달라 경계가 어긋나면 표시하지 않는다 (잘못 자르면 panic)
        if !line.is_char_boundary(at) || !line.is_char_boundary(at + q.len()) {
            return vec![(line, false)];
        }
        if at > i {
            out.push((&line[i..at], false));
        }
        out.push((&line[at..at + q.len()], true));
        i = at + q.len();
    }
    if i < line.len() || out.is_empty() {
        out.push((&line[i..], false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::tests::tweet;
    use crate::tweet::Quoted;

    #[test]
    fn search_text_author_quote_ignoring_case_and_decoration_with_wrap() {
        let mut q = tweet("3", "c", "nothing");
        q.quoted = Some(Quoted {
            id: "0".into(),
            screen_name: "zed".into(),
            name: "Z".into(),
            text: "Rust".into(),
            media: vec![],
        });
        let tweets = vec![tweet("1", "alice", "I like 𝐑𝐔𝐒𝐓"), tweet("2", "bob", "go"), q];
        assert!(matches(&tweets[0], "rust"));
        assert!(matches(&tweets[1], "@BOB"));
        assert!(matches(&tweets[2], "@zed"));
        assert!(!matches(&tweets[1], ""));
        assert_eq!(find_match(&tweets, "rust", 0, 1, false), Some(Hit { index: 2, wrapped: false }));
        assert_eq!(find_match(&tweets, "rust", 2, 1, false), Some(Hit { index: 0, wrapped: true }));
        assert_eq!(find_match(&tweets, "rust", 0, -1, false), Some(Hit { index: 2, wrapped: true }));
        assert_eq!(find_match(&tweets, "rust", 0, 1, true), Some(Hit { index: 0, wrapped: false }));
        assert_eq!(find_match(&tweets, "none", 0, 1, true), None);
        assert_eq!(match_position(&tweets, "rust", 2), (2, 2));
    }

    #[test]
    fn highlight_case_insensitive_many() {
        assert_eq!(highlight("Rust and rust", "RUST"), [("Rust", true), (" and ", false), ("rust", true)]);
        assert_eq!(highlight("abc", ""), [("abc", false)]);
        assert_eq!(highlight("abc", "x"), [("abc", false)]);
    }
}
