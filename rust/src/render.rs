//! Tweet → 평범한 애플리케이션 로그
//!
//! 기본(여러 줄): 스택트레이스처럼 헤더 한 줄 + 들여쓴 본문
//!   2026-11-27 10:38:55.924 INFO  [feed-worker] @alice media=1
//!       첫 줄
//!       둘째 줄
//! --oneline: 한 줄 (원문 줄바꿈은 ⏎)
use chrono::{Local, TimeZone};
use unicode_normalization::UnicodeNormalization;

use crate::tweet::{Media, MediaType, Tweet};
use crate::width::wrap;

pub const INDENT: &str = "    ";
const MIN_BODY_WIDTH: usize = 20;
const QUOTE_MAX: usize = 120;

/// 로컬 시각 `YYYY-MM-DD HH:MM:SS.mmm`
pub fn format_timestamp(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(d) => d.format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        None => "0000-00-00 00:00:00.000".into(),
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub struct RenderOptions {
    /// ANSI 스타일 사용 (TTY 일 때). 색은 쓰지 않고 흐리게/굵게만
    pub style: bool,
    /// 터미널 폭
    pub width: usize,
    pub oneline: bool,
}

fn dim(s: &str, o: &RenderOptions) -> String {
    if o.style { format!("\x1b[2m{s}\x1b[0m") } else { s.to_owned() }
}
fn bold(s: &str, o: &RenderOptions) -> String {
    if o.style { format!("\x1b[1m{s}\x1b[0m") } else { s.to_owned() }
}

/// NFKC 는 한글 자모(ㅋ U+314B)·반각 한글을 조합용 자모(ᄏ U+110F)로 바꿔서 ㅋㅋ 가 깨져 보인다. 그 범위는 건드리지 않는다
fn keep_as_is(c: char) -> bool {
    matches!(c, '\u{3130}'..='\u{318F}' | '\u{FFA0}'..='\u{FFDC}')
}

/// 장식용 유니코드(𝐊𝐈 𝐒𝐄𝐎, 전각 문자 등)를 일반 글자로, 빈 줄 여러 개는 하나로
pub fn clean_text(s: &str) -> String {
    let mut normalized = String::with_capacity(s.len());
    let mut run = String::new();
    for c in s.chars() {
        if keep_as_is(c) {
            normalized.extend(run.nfkc());
            run.clear();
            normalized.push(c);
        } else {
            run.push(c);
        }
    }
    normalized.extend(run.nfkc());

    // 줄 끝의 공백·탭을 지우고, 빈 줄이 두 개 넘게 이어지면 하나로
    let joined = normalized.split('\n').map(|l| l.trim_end_matches([' ', '\t'])).collect::<Vec<_>>().join("\n");
    let mut out = String::with_capacity(joined.len());
    let mut newlines = 0;
    for c in joined.chars() {
        newlines = if c == '\n' { newlines + 1 } else { 0 };
        if newlines <= 2 {
            out.push(c);
        }
    }
    out.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_owned()
}

/// 원문 줄바꿈(앞뒤 공백·빈 줄 포함)을 sep 하나로. clean_text 를 거친 글이라 앞뒤에는 줄바꿈이 없다
fn join_lines(s: &str, sep: &str) -> String {
    s.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(sep)
}

fn truncate_chars(s: &str, n: usize) -> String {
    if s.chars().count() > n { s.chars().take(n).collect::<String>() + "…" } else { s.to_owned() }
}

/// 스타일 없는 트윗 한 덩어리. 스트림 출력과 TUI 가 함께 쓴다
pub struct TweetBlock {
    /// 타임스탬프·레벨·스레드명 (고정 폭)
    pub prefix: String,
    /// @작성자
    pub who: String,
    /// via=@… media=N 등
    pub meta: String,
    pub body: Vec<String>,
    pub quote: Vec<String>,
}

impl TweetBlock {
    /// 헤더 한 줄 (스타일 없이)
    pub fn header(&self) -> String {
        if self.meta.is_empty() {
            format!("{} {}", self.prefix, self.who)
        } else {
            format!("{} {} {}", self.prefix, self.who, self.meta)
        }
    }
}

pub fn tweet_block(t: &Tweet, width: usize, thread: &str) -> TweetBlock {
    let mut meta = Vec::new();
    if let Some(by) = &t.retweeted_by {
        meta.push(format!("via=@{by}"));
    }
    if let Some(to) = &t.reply_to {
        meta.push(format!("reply_to=@{to}"));
    }
    if t.media_count > 0 {
        meta.push(format!("media={}", t.media_count));
    }
    let body_width = MIN_BODY_WIDTH.max(width.saturating_sub(INDENT.len()));
    let text = clean_text(&t.text);
    let indent = |lines: Vec<String>| lines.into_iter().map(|l| format!("{INDENT}{l}")).collect::<Vec<_>>();
    let quote = t.quoted.as_ref().map(|q| {
        format!("> @{}: {}", q.screen_name, truncate_chars(&join_lines(&clean_text(&q.text), " "), QUOTE_MAX))
    });
    TweetBlock {
        prefix: format!("{} INFO  [{thread}]", format_timestamp(t.created_at)),
        who: format!("@{}", t.author.screen_name),
        meta: meta.join(" "),
        body: if text.is_empty() { vec![] } else { indent(wrap(&text, body_width)) },
        quote: quote.map_or_else(Vec::new, |q| indent(wrap(&q, body_width))),
    }
}

/// 스트림 출력용 (파이프로 보낼 때)
pub fn render_tweet(t: &Tweet, o: &RenderOptions) -> String {
    if o.oneline {
        let header = format!("{} INFO  [feed-worker]", format_timestamp(t.created_at));
        let mut who = vec![format!("@{}", t.author.screen_name)];
        if let Some(by) = &t.retweeted_by {
            who.push(format!("via=@{by}"));
        }
        if t.media_count > 0 {
            who.push(format!("media={}", t.media_count));
        }
        let mut line = format!("{}: {}", who.join(" "), join_lines(&clean_text(&t.text), " ⏎ "));
        if let Some(q) = &t.quoted {
            line += &format!(
                " quote=@{}: {}",
                q.screen_name,
                truncate_chars(&join_lines(&clean_text(&q.text), " ⏎ "), QUOTE_MAX)
            );
        }
        return format!("{} {line}", dim(&header, o));
    }
    let b = tweet_block(t, o.width, "feed-worker");
    let meta = if b.meta.is_empty() { String::new() } else { format!(" {}", dim(&b.meta, o)) };
    let mut lines = vec![format!("{} {}{meta}", dim(&b.prefix, o), bold(&b.who, o))];
    lines.extend(b.body);
    lines.extend(b.quote.iter().map(|l| dim(l, o)));
    lines.join("\n")
}

pub fn render_system(message: &str, style: bool, level: &str) -> String {
    let o = RenderOptions { style, width: 0, oneline: false };
    format!("{} {level} [bootstrap] {message}", dim(&format_timestamp(now_ms()), &o))
}

fn count(n: i64) -> String {
    if n >= 100_000 {
        format!("{}k", (n as f64 / 1000.0).round())
    } else if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

/// 상세 화면에서 썸네일을 그릴 자리. `{THUMB_MARK}{첨부 번호}:{줄 번호}` 형태의 빈 줄로 넣고, TUI 가 그 자리에 이미지를 그린다
pub const THUMB_MARK: &str = "\0thumb:";

pub fn parse_thumb_mark(line: &str) -> Option<(usize, usize)> {
    let (index, row) = line.strip_prefix(THUMB_MARK)?.split_once(':')?;
    Some((index.parse().ok()?, row.parse().ok()?))
}

/// 상세 화면 답글 상태
#[derive(Debug, Clone, PartialEq)]
pub enum Replies {
    Loading,
    Failed,
    Loaded(Vec<Tweet>),
}

/// 고를 수 있는 답글·상위 트윗. line 은 헤더 줄, end 는 블록이 끝난 다음 줄
#[derive(Debug, Clone)]
pub struct Block {
    pub tweet: Tweet,
    pub line: usize,
    pub end: usize,
}

pub struct DetailView {
    pub lines: Vec<String>,
    /// 고를 수 있는 트윗(답글, 그다음 in_reply_to). 화면에 나오는 순서
    pub blocks: Vec<Block>,
}

fn kv(k: &str, v: &str) -> String {
    format!("{k:<12}{v}")
}

/// 상세 화면: 로그 이벤트 하나를 펼쳐 보는 것처럼 key/value 로 보여준다.
/// 줄 단위로 돌려주고, 스크롤·스타일은 TUI 가 맡는다.
/// thumb_rows > 0 이면 첨부마다 그만큼 썸네일 자리를 비워 둔다. 첨부 번호는 [본문 첨부…, 인용 트윗 첨부…] 순서
pub fn detail_view(t: &Tweet, width: usize, replies: &Replies, parents: &[Tweet], thumb_rows: usize) -> DetailView {
    let mut blocks = Vec::new();
    let m = &t.metrics;
    let mut metrics = vec![
        format!("replies={}", count(m.replies)),
        format!("retweets={}", count(m.retweets)),
        format!("quotes={}", count(m.quotes)),
        format!("likes={}", count(m.likes)),
    ];
    if let Some(v) = m.views {
        metrics.push(format!("views={}", count(v)));
    }
    if t.liked {
        metrics.push("liked=true".into());
    }
    let name = |n: &str| if n.is_empty() { String::new() } else { format!(" ({})", clean_text(n)) };
    let mut out = vec![
        kv("event.id", &t.id),
        kv("author", &format!("@{}{}", t.author.screen_name, name(&t.author.name))),
        kv("timestamp", &format_timestamp(t.created_at)),
        kv("url", &t.url()),
    ];
    if let Some(by) = &t.retweeted_by {
        out.push(kv("via", &format!("@{by}")));
    }
    if let Some(to) = &t.reply_to {
        out.push(kv("reply_to", &format!("@{to}")));
    }
    out.extend([kv("metrics", &metrics.join(" ")), String::new(), "message:".into()]);
    let body_width = MIN_BODY_WIDTH.max(width.saturating_sub(INDENT.len()));
    let body = |text: &str| {
        let text = clean_text(text);
        wrap(if text.is_empty() { "(empty)" } else { &text }, body_width)
            .into_iter()
            .map(|l| format!("{INDENT}{l}"))
            .collect::<Vec<_>>()
    };
    out.extend(body(&t.text));
    let media_lines = |media: &[Media], offset: usize| {
        let mut lines = Vec::new();
        for (i, x) in media.iter().enumerate() {
            let size = x.width.map_or(String::new(), |w| format!(" {w}x{}", x.height.unwrap_or(0)));
            let kind = match x.kind {
                MediaType::Photo => "photo",
                MediaType::Video => "video",
                MediaType::AnimatedGif => "animated_gif",
            };
            let target = if x.kind == MediaType::Photo { &x.url } else { &x.link };
            lines.push(format!("{INDENT}[{}] {kind}{size} {target}", offset + i + 1));
            lines.extend((0..thumb_rows).map(|row| format!("{THUMB_MARK}{}:{row}", offset + i)));
        }
        lines
    };
    if !t.media.is_empty() {
        out.extend([String::new(), "attachments:".into()]);
        out.extend(media_lines(&t.media, 0));
    }
    if let Some(q) = &t.quoted {
        out.extend([String::new(), format!("quoted:     @{}{}", q.screen_name, name(&q.name))]);
        out.extend(body(&q.text));
        out.extend(media_lines(&q.media, t.media.len()));
    }
    let mut push_blocks = |out: &mut Vec<String>, tweets: &[Tweet], thread: &str| {
        for r in tweets {
            let b = tweet_block(r, width.saturating_sub(INDENT.len()), thread);
            let line = out.len();
            out.push(format!("{INDENT}{}", b.header()));
            out.extend(b.body.iter().chain(&b.quote).map(|l| format!("{INDENT}{l}")));
            blocks.push(Block { tweet: r.clone(), line, end: out.len() });
        }
    };
    out.extend([String::new(), "replies:".into()]);
    match replies {
        Replies::Loading => out.push(format!("{INDENT}loading…")),
        Replies::Failed => out.push(format!("{INDENT}failed to load")),
        Replies::Loaded(list) if list.is_empty() => out.push(format!("{INDENT}(none)")),
        Replies::Loaded(list) => push_blocks(&mut out, list, "reply"),
    }
    // 상위 대화는 본문·답글 흐름과 섞이지 않게 맨 아래에 따로 둔다
    if !parents.is_empty() {
        out.extend([String::new(), "in_reply_to:".into()]);
        push_blocks(&mut out, parents, "parent");
    }
    DetailView { lines: out, blocks }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tweet::{Author, Metrics, Quoted};

    pub fn tweet(id: &str, screen: &str, text: &str) -> Tweet {
        Tweet {
            id: id.into(),
            author: Author { screen_name: screen.into(), name: screen.to_uppercase() },
            text: text.into(),
            created_at: 1_795_741_200_000,
            media_count: 0,
            media: vec![],
            metrics: Metrics::default(),
            liked: false,
            retweeted_by: None,
            reply_to: None,
            conversation_id: None,
            quoted: None,
        }
    }

    fn photo(n: i64) -> Media {
        Media {
            kind: MediaType::Photo,
            url: format!("https://pbs.twimg.com/media/{n}.jpg"),
            link: format!("https://x.com/a/status/1/photo/{n}"),
            width: Some(800),
            height: Some(600),
        }
    }

    #[test]
    fn clean_decorative_unicode() {
        assert_eq!(clean_text("𝐁𝐄𝐒𝐓 ＡＢＣ"), "BEST ABC");
        assert_eq!(clean_text("ㅋㅋㅋ"), "ㅋㅋㅋ");
        assert_eq!(clean_text("a  \nb"), "a\nb");
        assert_eq!(clean_text("a\n\n\n\nb"), "a\n\nb");
        assert_eq!(clean_text("a\n\nb"), "a\n\nb");
        assert_eq!(clean_text("\n\n a \n"), "a");
    }

    #[test]
    fn multiline_header_and_indented_body() {
        let mut t = tweet("1", "alice", "first\nsecond");
        t.retweeted_by = Some("bob".into());
        t.media_count = 1;
        let s = render_tweet(&t, &RenderOptions { style: false, width: 80, oneline: false });
        let lines: Vec<_> = s.lines().collect();
        assert!(lines[0].ends_with(" INFO  [feed-worker] @alice via=@bob media=1"), "{}", lines[0]);
        assert_eq!(&lines[1..], ["    first", "    second"]);
    }

    #[test]
    fn oneline_render() {
        let mut t = tweet("1", "a", "long\nlong");
        t.quoted = Some(Quoted {
            id: "0".into(),
            screen_name: "q".into(),
            name: "Q".into(),
            text: "x\ny".into(),
            media: vec![],
        });
        let s = render_tweet(&t, &RenderOptions { style: false, width: 80, oneline: true });
        assert!(s.ends_with("INFO  [feed-worker] @a: long ⏎ long quote=@q: x ⏎ y"), "{s}");
    }

    #[test]
    fn detail_kv_body_attachments_replies() {
        let mut t = tweet("5", "a", "pic");
        t.media = vec![photo(1)];
        t.metrics.views = Some(123_456);
        t.metrics.likes = 12_345;
        let v = detail_view(&t, 80, &Replies::Loaded(vec![tweet("6", "b", "re")]), &[], 0);
        assert_eq!(v.lines[0], "event.id    5");
        assert!(v.lines.contains(&"author      @a (A)".to_owned()));
        assert!(v.lines.iter().any(|l| l.contains("likes=12.3k") && l.contains("views=123k")));
        assert!(v.lines.contains(&"    [1] photo 800x600 https://pbs.twimg.com/media/1.jpg".to_owned()));
        assert_eq!(v.blocks.len(), 1);
        assert!(v.lines[v.blocks[0].line].ends_with("INFO  [reply] @b"));
        assert_eq!(detail_view(&t, 80, &Replies::Loading, &[], 0).lines.last().unwrap(), "    loading…");
    }

    #[test]
    fn detail_thumb_rows_continue_numbering_into_quote() {
        let mut t = tweet("5", "a", "pic");
        t.media = vec![photo(1)];
        t.quoted = Some(Quoted {
            id: "0".into(),
            screen_name: "q".into(),
            name: String::new(),
            text: "q".into(),
            media: vec![photo(2)],
        });
        let marks: Vec<_> = detail_view(&t, 60, &Replies::Loaded(vec![]), &[], 2)
            .lines
            .iter()
            .filter_map(|l| parse_thumb_mark(l))
            .collect();
        assert_eq!(marks, [(0, 0), (0, 1), (1, 0), (1, 1)]);
        assert!(
            !detail_view(&t, 60, &Replies::Loaded(vec![]), &[], 0).lines.iter().any(|l| parse_thumb_mark(l).is_some())
        );
    }

    #[test]
    fn detail_order_body_replies_then_parents_with_block_ranges() {
        let t = tweet("5", "a", "body");
        let v =
            detail_view(&t, 80, &Replies::Loaded(vec![tweet("6", "b", "re\nply")]), &[tweet("4", "p", "parent")], 0);
        let at = |s: &str| v.lines.iter().position(|l| l == s).unwrap();
        assert!(at("message:") < at("replies:") && at("replies:") < at("in_reply_to:"));
        let ids: Vec<_> = v.blocks.iter().map(|b| b.tweet.id.as_str()).collect();
        assert_eq!(ids, ["6", "4"]);
        assert_eq!(v.blocks[0].end - v.blocks[0].line, 3); // 헤더 + 두 줄
        assert_eq!(v.blocks[1].line, at("in_reply_to:") + 1);
    }
}
