//! x.com GraphQL 타임라인 응답 → Tweet 목록.
//! 응답 구조는 공개 스펙이 아니라 언제든 바뀔 수 있으므로, 모르는 모양은 버리고 넘어간다 (panic·에러를 내지 않는다).
//! 그래서 구조체로 역직렬화하지 않고 serde_json::Value 를 경로로 따라간다.
use serde_json::Value;

use crate::tweet::{Author, Media, MediaType, Metrics, Quoted, Tweet};

const TWITTER_EPOCH_MS: u128 = 1_288_834_974_657;

/// JS 의 `a?.b?.c` 처럼 경로를 따라간다. 없거나 null 이면 None (`??` 로 넘어가는 경우와 같다)
fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for key in path {
        cur = cur.get(key)?;
    }
    (!cur.is_null()).then_some(cur)
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    at(v, path)?.as_str()
}

/// 문자열이나 숫자를 문자열로 (JS 의 String(v))
fn string_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn array_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Vec<Value>> {
    at(v, path)?.as_array()
}

/// 홈(추천·팔로잉), 트윗 상세(TweetDetail), 프로필 글 목록(UserTweets) 응답의 instructions 위치
fn instructions_of(body: &Value) -> &[Value] {
    const PATHS: [&[&str]; 4] = [
        &["data", "home", "home_timeline_urt", "instructions"],
        &["data", "threaded_conversation_with_injections_v2", "instructions"],
        // 프로필 글 목록(UserTweets): 응답마다 timeline_v2 / timeline 둘 중 하나를 쓴다
        &["data", "user", "result", "timeline_v2", "timeline", "instructions"],
        &["data", "user", "result", "timeline", "timeline", "instructions"],
    ];
    PATHS.iter().find_map(|p| at(body, p)).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// instructions 의 모든 엔트리. TimelineAddEntries 는 entries, TimelinePinEntry 는 entry 하나
fn entries_of(body: &Value) -> impl Iterator<Item = &Value> {
    instructions_of(body).iter().flat_map(|ins| match (at(ins, &["entries"]), at(ins, &["entry"])) {
        (Some(Value::Array(list)), _) => list.iter().collect::<Vec<_>>(),
        (Some(_), _) => vec![],
        (None, Some(entry)) => vec![entry],
        (None, None) => vec![],
    })
}

fn entry_id(entry: &Value) -> String {
    at(entry, &["entryId"]).and_then(string_of).unwrap_or_default()
}

/// 단일 트윗 엔트리와 대화 묶음(TimelineTimelineModule) 둘 다 처리
fn item_contents(entry: &Value) -> Vec<&Value> {
    let Some(content) = at(entry, &["content"]) else { return vec![] };
    if let Some(item) = at(content, &["itemContent"]) {
        return vec![item];
    }
    match array_at(content, &["items"]) {
        Some(items) => items.iter().filter_map(|i| at(i, &["item", "itemContent"])).collect(),
        None => vec![],
    }
}

/// 엔트리 안의 트윗들. 광고는 뺀다
fn tweets_in(entry: &Value) -> impl Iterator<Item = Tweet> {
    item_contents(entry)
        .into_iter()
        .filter(|item| at(item, &["promotedMetadata"]).is_none())
        .filter_map(|item| to_tweet(at(item, &["tweet_results", "result"])?))
}

pub fn parse_timeline(body: &Value) -> Vec<Tweet> {
    entries_of(body)
        .filter(|entry| !entry_id(entry).starts_with("promoted-")) // 광고 제외
        .flat_map(tweets_in)
        .collect()
}

#[derive(Debug, Default)]
pub struct Conversation {
    /// 상세를 연 트윗 (응답에서 못 찾으면 None)
    pub focal: Option<Tweet>,
    /// 이 트윗이 답글이면, 위쪽 대화
    pub parents: Vec<Tweet>,
    pub replies: Vec<Tweet>,
}

/// 트윗 상세(TweetDetail) 응답 → 상위 트윗 / 이 트윗 / 답글. 응답 순서가 [상위…, 이 트윗, 답글…] 이다
pub fn parse_conversation(body: &Value, focal_id: &str) -> Conversation {
    // 상세 응답에서 쓰는 엔트리: 트윗 본문·상위 트윗(tweet-…)과 답글 묶음(conversationthread-…).
    // 관련 트윗 추천(tweetdetailrelatedtweets-…)·커서·라벨 등은 버린다.
    let mut tweets: Vec<Tweet> = entries_of(body)
        .filter(|entry| {
            let id = entry_id(entry);
            id.starts_with("tweet-") || id.starts_with("conversationthread-")
        })
        .flat_map(tweets_in)
        .collect();

    let Some(index) = tweets.iter().position(|t| t.id == focal_id) else {
        return Conversation { focal: None, parents: vec![], replies: tweets };
    };
    let replies = tweets.split_off(index + 1);
    let focal = tweets.pop().expect("index 위치의 트윗");
    let parents = tweets;

    // 엔트리 이름이 바뀌어도 관련 트윗은 다른 대화라서 대화 id 로 한 번 더 거른다
    let same_conversation = |t: &Tweet| match (&focal.conversation_id, &t.conversation_id) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    Conversation {
        parents: parents.into_iter().filter(|t| same_conversation(t)).collect(),
        replies: replies.into_iter().filter(|t| t.id != focal_id && same_conversation(t)).collect(),
        focal: Some(focal),
    }
}

fn unwrap(result: &Value) -> Option<&Value> {
    if str_at(result, &["__typename"]) == Some("TweetWithVisibilityResults") {
        return at(result, &["tweet"]);
    }
    Some(result)
}

fn user_of(result: &Value) -> Author {
    let u = at(result, &["core", "user_results", "result"]);
    // 최근 응답은 core.*, 예전 응답은 legacy.* 에 있다
    let field = |key: &str| {
        u.and_then(|u| str_at(u, &["core", key]).or_else(|| str_at(u, &["legacy", key]))).map(str::to_owned)
    };
    Author {
        screen_name: field("screen_name").unwrap_or_else(|| "unknown".into()),
        name: field("name").unwrap_or_default(),
    }
}

pub fn to_tweet(raw: &Value) -> Option<Tweet> {
    let r = unwrap(raw)?;
    let legacy = at(r, &["legacy"])?;
    let author = user_of(r);

    if let Some(retweeted) = at(legacy, &["retweeted_status_result", "result"])
        && let Some(inner) = to_tweet(retweeted)
    {
        return Some(Tweet { retweeted_by: Some(author.screen_name), ..inner });
    }

    let id = at(r, &["rest_id"]).or_else(|| at(legacy, &["id_str"])).and_then(string_of).unwrap_or_default();
    let quoted = at(r, &["quoted_status_result", "result"]).and_then(unwrap).and_then(|q| {
        let q_legacy = at(q, &["legacy"])?;
        let Author { screen_name, name } = user_of(q);
        Some(Quoted {
            id: at(q, &["rest_id"]).or_else(|| at(q_legacy, &["id_str"])).and_then(string_of).unwrap_or_default(),
            screen_name,
            name,
            text: text_of(q),
            media: media_of(q_legacy),
        })
    });
    let media = media_of(legacy);
    let media_count = array_at(legacy, &["extended_entities", "media"])
        .or_else(|| array_at(legacy, &["entities", "media"]))
        .map_or(media.len(), Vec::len);

    Some(Tweet {
        created_at: time_of(&id, str_at(legacy, &["created_at"])),
        id,
        author,
        text: text_of(r),
        media_count,
        media,
        metrics: metrics_of(r),
        liked: at(legacy, &["favorited"]) == Some(&Value::Bool(true)),
        retweeted_by: None,
        reply_to: str_at(legacy, &["in_reply_to_screen_name"]).map(str::to_owned),
        conversation_id: str_at(legacy, &["conversation_id_str"]).map(str::to_owned),
        quoted,
    })
}

/// 숫자, 또는 숫자 모양 문자열("555"). 아니면 0
fn num(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::String(s)) => s.trim().parse::<f64>().map_or(0, |f| f as i64),
        Some(Value::Bool(b)) => *b as i64,
        _ => 0,
    }
}

fn metrics_of(r: &Value) -> Metrics {
    let count = |key: &str| num(at(r, &["legacy", key]));
    Metrics {
        replies: count("reply_count"),
        retweets: count("retweet_count"),
        quotes: count("quote_count"),
        likes: count("favorite_count"),
        bookmarks: count("bookmark_count"),
        views: at(r, &["views", "count"]).map(|v| num(Some(v))),
    }
}

fn media_of(legacy: &Value) -> Vec<Media> {
    let Some(list) =
        array_at(legacy, &["extended_entities", "media"]).or_else(|| array_at(legacy, &["entities", "media"]))
    else {
        return vec![];
    };
    list.iter()
        .filter_map(|m| {
            let url = str_at(m, &["media_url_https"])?;
            let kind = match str_at(m, &["type"]) {
                Some("video") => MediaType::Video,
                Some("animated_gif") => MediaType::AnimatedGif,
                _ => MediaType::Photo,
            };
            Some(Media {
                kind,
                url: url.to_owned(),
                link: str_at(m, &["expanded_url"]).unwrap_or(url).to_owned(),
                width: at(m, &["original_info", "width"]).and_then(Value::as_i64),
                height: at(m, &["original_info", "height"]).and_then(Value::as_i64),
            })
        })
        .collect()
}

fn text_of(r: &Value) -> String {
    let note = at(r, &["note_tweet", "note_tweet_results", "result"]); // 긴 트윗
    let mut text = note
        .and_then(|n| str_at(n, &["text"]))
        .or_else(|| str_at(r, &["legacy", "full_text"]))
        .unwrap_or_default()
        .to_owned();
    let entities = note.and_then(|n| at(n, &["entity_set"])).or_else(|| at(r, &["legacy", "entities"]));

    for u in entities.and_then(|e| array_at(e, &["urls"])).into_iter().flatten() {
        if let Some(url) = str_at(u, &["url"]).filter(|s| !s.is_empty()) {
            let to = str_at(u, &["expanded_url"]).or_else(|| str_at(u, &["display_url"])).unwrap_or(url);
            text = text.replace(url, to);
        }
    }
    // 이미지 링크(t.co)는 본문에서 지우고 media=N 으로 따로 표시한다
    for m in array_at(r, &["legacy", "entities", "media"]).into_iter().flatten() {
        if let Some(url) = str_at(m, &["url"]).filter(|s| !s.is_empty()) {
            text = text.replace(url, "");
        }
    }
    decode_entities(&text).trim_matches(is_js_whitespace).to_owned()
}

/// JS 의 String.prototype.trim 이 지우는 문자 (유니코드 공백 + BOM)
fn is_js_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// snowflake id 에 ms 단위 시각이 들어 있다. 실패하면 created_at, 그것도 없으면 지금
fn time_of(id: &str, created_at: Option<&str>) -> i64 {
    if !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n) = id.parse::<u128>()
    {
        return ((n >> 22) + TWITTER_EPOCH_MS) as i64;
    }
    created_at
        .and_then(|s| chrono::DateTime::parse_from_str(s, "%a %b %d %H:%M:%S %z %Y").ok())
        .map_or_else(|| chrono::Utc::now().timestamp_millis(), |d| d.timestamp_millis())
}

#[cfg(test)]
mod tests {
    //! parse.test.ts 와 같은 합성 fixture: 실제 x.com 응답의 모양만 흉내 낸 것
    use super::*;
    use serde_json::{Value, json};

    fn user(screen_name: &str, use_core: bool) -> Value {
        if use_core {
            json!({ "result": { "core": { "screen_name": screen_name, "name": screen_name.to_uppercase() } } })
        } else {
            json!({ "result": { "legacy": { "screen_name": screen_name, "name": "L" } } })
        }
    }

    fn tweet(id: &str, screen: &str, full_text: &str, extra: Value) -> Value {
        let mut legacy = json!({ "id_str": id, "full_text": full_text, "created_at": "Fri Nov 27 01:00:00 +0000 2026", "entities": {} });
        merge(&mut legacy, extra);
        json!({ "__typename": "Tweet", "rest_id": id, "core": { "user_results": user(screen, true) }, "legacy": legacy })
    }

    fn merge(target: &mut Value, extra: Value) {
        if let (Value::Object(t), Value::Object(e)) = (target, extra) {
            t.extend(e);
        }
    }

    fn entry(entry_id: &str, result: Value, item_extra: Value) -> Value {
        let mut item = json!({ "tweet_results": { "result": result } });
        merge(&mut item, item_extra);
        json!({ "entryId": entry_id, "content": { "itemContent": item } })
    }

    fn body(entries: Vec<Value>) -> Value {
        json!({ "data": { "home": { "home_timeline_urt": { "instructions": [{ "type": "TimelineAddEntries", "entries": entries }] } } } })
    }

    fn texts(tweets: &[Tweet]) -> Vec<&str> {
        tweets.iter().map(|t| t.text.as_str()).collect()
    }

    #[test]
    fn plain_tweet_author_text_snowflake_time() {
        let t = &parse_timeline(&body(vec![entry(
            "tweet-1",
            tweet("1861234567890123456", "alice", "hello", json!({})),
            json!({}),
        )]))[0];
        assert_eq!(t.author.screen_name, "alice");
        assert_eq!(t.text, "hello");
        assert_eq!(t.created_at, ((1861234567890123456u128 >> 22) + 1288834974657) as i64);
    }

    #[test]
    fn old_shape_legacy_screen_name() {
        let mut r = tweet("1", "x", "hi", json!({}));
        r["core"] = json!({ "user_results": user("bob", false) });
        assert_eq!(parse_timeline(&body(vec![entry("tweet-1", r, json!({}))]))[0].author.screen_name, "bob");
    }

    #[test]
    fn created_at_when_id_is_not_a_snowflake() {
        let t = &parse_timeline(&body(vec![entry("tweet-1", tweet("x1", "a", "hi", json!({})), json!({}))]))[0];
        assert_eq!(t.created_at, 1_795_741_200_000); // 2026-11-27T01:00:00Z
    }

    #[test]
    fn skips_ads() {
        let tweets = parse_timeline(&body(vec![
            entry("promoted-tweet-1", tweet("1", "ad", "buy", json!({})), json!({})),
            entry("tweet-2", tweet("2", "ad2", "buy", json!({})), json!({ "promotedMetadata": {} })),
            entry("tweet-3", tweet("3", "ok", "real", json!({})), json!({})),
        ]));
        let names: Vec<_> = tweets.iter().map(|t| t.author.screen_name.as_str()).collect();
        assert_eq!(names, ["ok"]);
    }

    #[test]
    fn retweet_is_original_author_via_retweeter() {
        let rt = tweet(
            "10",
            "carol",
            "RT @dave: orig",
            json!({ "retweeted_status_result": { "result": tweet("9", "dave", "orig", json!({})) } }),
        );
        let t = &parse_timeline(&body(vec![entry("tweet-10", rt, json!({}))]))[0];
        assert_eq!(t.author.screen_name, "dave");
        assert_eq!(t.retweeted_by.as_deref(), Some("carol"));
        assert_eq!(t.text, "orig");
    }

    #[test]
    fn visibility_wrapper_and_conversation_module() {
        let tweets = parse_timeline(&body(vec![json!({ "entryId": "home-conversation-1", "content": { "items": [
            { "item": { "itemContent": { "tweet_results": { "result": { "__typename": "TweetWithVisibilityResults", "tweet": tweet("1", "a", "one", json!({})) } } } } },
            { "item": { "itemContent": { "tweet_results": { "result": tweet("2", "b", "two", json!({})) } } } },
        ] } })]));
        assert_eq!(texts(&tweets), ["one", "two"]);
    }

    #[test]
    fn links_media_links_entities_long_tweet_quote() {
        let mut r = tweet(
            "1",
            "a",
            "a &amp; b https://t.co/u https://t.co/m",
            json!({
                "entities": { "urls": [{ "url": "https://t.co/u", "expanded_url": "https://example.com" }], "media": [{ "url": "https://t.co/m" }] },
                "extended_entities": { "media": [{}, {}] },
            }),
        );
        r["quoted_status_result"] = json!({ "result": tweet("0", "q", "quoted text", json!({})) });
        let t = &parse_timeline(&body(vec![entry("tweet-1", r, json!({}))]))[0];
        assert_eq!(t.text, "a & b https://example.com");
        assert_eq!(t.media_count, 2);
        assert_eq!(
            t.quoted,
            Some(Quoted {
                id: "0".into(),
                screen_name: "q".into(),
                name: "Q".into(),
                text: "quoted text".into(),
                media: vec![]
            })
        );

        let mut note = tweet("2", "a", "short…", json!({}));
        note["note_tweet"] = json!({ "note_tweet_results": { "result": { "text": "long\nlong", "entity_set": {} } } });
        assert_eq!(parse_timeline(&body(vec![entry("tweet-2", note, json!({}))]))[0].text, "long\nlong");
    }

    #[test]
    fn media_metrics_liked_tweet_detail() {
        let mut r = tweet(
            "5",
            "a",
            "pic",
            json!({
                "favorite_count": 12, "retweet_count": 3, "reply_count": 2, "quote_count": 1, "bookmark_count": 0, "favorited": true,
                "in_reply_to_screen_name": "b",
                "extended_entities": { "media": [
                    { "type": "photo", "media_url_https": "https://pbs.twimg.com/media/p.jpg", "expanded_url": "https://x.com/a/status/5/photo/1", "original_info": { "width": 800, "height": 600 } },
                    { "type": "video", "media_url_https": "https://pbs.twimg.com/thumb.jpg", "expanded_url": "https://x.com/a/status/5/video/1" },
                ] },
            }),
        );
        r["views"] = json!({ "count": "555" });
        let detail = json!({ "data": { "threaded_conversation_with_injections_v2": { "instructions": [{ "entries": [entry("tweet-5", r, json!({}))] }] } } });
        let t = &parse_timeline(&detail)[0];
        assert_eq!(
            t.metrics,
            Metrics { replies: 2, retweets: 3, quotes: 1, likes: 12, bookmarks: 0, views: Some(555) }
        );
        assert!(t.liked);
        assert_eq!(t.reply_to.as_deref(), Some("b"));
        let media: Vec<_> = t.media.iter().map(|m| (m.kind, m.url.as_str(), m.width)).collect();
        assert_eq!(
            media,
            [
                (MediaType::Photo, "https://pbs.twimg.com/media/p.jpg", Some(800)),
                (MediaType::Video, "https://pbs.twimg.com/thumb.jpg", None),
            ]
        );
    }

    #[test]
    fn conversation_parents_focal_replies_without_related() {
        let conv = |id: &str, screen: &str, conversation: &str| {
            tweet(id, screen, id, json!({ "conversation_id_str": conversation }))
        };
        let module = |entry_id: &str, results: Vec<Value>| {
            let items: Vec<_> = results
                .into_iter()
                .map(|result| json!({ "item": { "itemContent": { "tweet_results": { "result": result } } } }))
                .collect();
            json!({ "entryId": entry_id, "content": { "items": items } })
        };
        let detail = json!({ "data": { "threaded_conversation_with_injections_v2": { "instructions": [{ "type": "TimelineAddEntries", "entries": [
            entry("tweet-10", conv("10", "root", "10"), json!({})),
            entry("tweet-11", conv("11", "me", "10"), json!({})),
            module("conversationthread-12", vec![conv("12", "r1", "10"), conv("13", "me", "10")]),
            module("tweetdetailrelatedtweets-99", vec![conv("98", "other", "98")]),
            // 엔트리 이름이 같아도 다른 대화면 제외
            module("conversationthread-97", vec![conv("97", "other", "96")]),
            { "entryId": "cursor-bottom-1", "content": { "value": "x" } },
        ] }] } } });
        let c = parse_conversation(&detail, "11");
        let ids = |ts: &[Tweet]| ts.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(c.focal.as_ref().map(|t| t.id.as_str()), Some("11"));
        assert_eq!(ids(&c.parents), ["10"]);
        assert_eq!(ids(&c.replies), ["12", "13"]);
        assert!(parse_conversation(&detail, "missing").focal.is_none());
    }

    #[test]
    fn profile_timeline_v2_and_timeline_with_pinned() {
        let instructions = json!([
            { "type": "TimelinePinEntry", "entry": entry("tweet-1", tweet("1", "me", "pinned", json!({})), json!({})) },
            { "type": "TimelineAddEntries", "entries": [
                entry("tweet-2", tweet("2", "me", "two", json!({})), json!({})),
                { "entryId": "who-to-follow-1", "content": { "items": [{ "item": { "itemContent": { "user_results": {} } } }] } },
                { "entryId": "cursor-bottom-1", "content": { "value": "x" } },
            ] },
        ]);
        for key in ["timeline_v2", "timeline"] {
            let body = json!({ "data": { "user": { "result": { key: { "timeline": { "instructions": instructions.clone() } } } } } });
            assert_eq!(texts(&parse_timeline(&body)), ["pinned", "two"], "{key}");
        }
    }

    #[test]
    fn unknown_shapes_give_empty_list() {
        assert!(parse_timeline(&Value::Null).is_empty());
        assert!(parse_timeline(&json!({ "data": {} })).is_empty());
        assert!(
            parse_timeline(&body(vec![json!({ "entryId": "cursor-top", "content": { "value": "x" } })])).is_empty()
        );
        assert!(
            parse_timeline(&json!({ "data": { "home": { "home_timeline_urt": { "instructions": "oops" } } } }))
                .is_empty()
        );
    }
}
