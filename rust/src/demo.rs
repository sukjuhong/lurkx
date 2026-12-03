//! 개발 모드(--demo): Chrome·x.com 없이 합성 데이터로 화면을 띄운다.
//! x.com 응답과 같은 모양의 JSON 을 만들어 넘기므로 파서·화면이 그대로 동작한다.
//! 실제 덤프(.dump/)는 쓰지 않는다. 사람·글은 모두 지어낸 것이다.
//! 난수를 쓰는 순서까지 TS 버전(demo.ts)과 같아서, 시드가 같으면 같은 응답이 나온다 (tests/golden.rs 로 확인).
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::render::now_ms;
use crate::rng::Rng;
use crate::watcher::{Backend, Command, Event, HomeTab, Outcome};

const TWITTER_EPOCH_MS: i64 = 1_288_834_974_657;
/// 한 번에 받는 트윗 수, 더 불러올 수 있는 페이지 수 (그 뒤로는 끝)
const PAGE_SIZE: usize = 20;
const MAX_PAGES: usize = 6;
const PROFILE_PAGE_SIZE: usize = 12;
const MAX_PROFILE_PAGES: usize = 3;
/// 응답 간격(분). 실제 타임라인처럼 들쭉날쭉하게
const GAP_MINUTES: (i64, i64) = (2, 40);

type User = (&'static str, &'static str);

const USERS: [User; 10] = [
    ("alice", "Alice"),
    ("bob_builds", "Bob"),
    ("carol", "Carol 🌿"),
    ("dave_ops", "Dave"),
    ("eun_ji", "은지"),
    ("frank", "Frank"),
    ("grace_dev", "Grace"),
    ("hana", "ハナ"),
    ("ivan", "Ivan"),
    ("jun_k", "준"),
];

const TEXTS: [&str; 22] = [
    "what should I get for lunch",
    "deploy done\nheading home",
    "hot take: tabs are fine",
    "finally fixed the flaky test. it was the timezone. it is always the timezone",
    "coffee #3 and it is not even 11",
    "오늘 회의만 네 개 😇",
    "퇴근길 지하철에서 읽기 좋은 글 추천 받아요",
    "reading the release notes so you don't have to:\n1. faster builds\n2. fewer bugs\n3. new bugs",
    "is it just me or did the week go by in a blink",
    "新しいキーボードが届いた ⌨️",
    "tried the new ramen place downtown. 8/10, would slurp again",
    "TIL you can pipe almost anything into less and it will just work",
    "the 𝐁𝐄𝐒𝐓 part of friday is pretending monday does not exist",
    "shipping small and often > shipping big and rarely",
    "비 온다 우산 챙기세요 ☔",
    "my plants are thriving and my side project is not",
    "long thread incoming. or maybe not. we will see",
    "reminder: back up your stuff",
    "https://example.com/blog/terminal-tips worth a read",
    "ㅋㅋㅋㅋ 이거 진짜 웃기다",
    "pair programming with my cat. she keeps pressing esc",
    "one more feature and then I will write tests. famous last words",
];

const REPLIES: [&str; 10] = [
    "same here",
    "this is the way",
    "ㅋㅋㅋ 공감",
    "source?",
    "big if true",
    "can confirm",
    "wait, really?",
    "saving this for later",
    "lol",
    "👀",
];

/// 시각이 들어 있는 snowflake id. 파서는 id 에서 시각을 읽는다
pub fn snowflake(ms: i64, seq: u32) -> String {
    ((((ms - TWITTER_EPOCH_MS) as u64) << 22) | u64::from(seq & 0x3f_ffff)).to_string()
}

/// 자기 글에 자기가 답글을 달지 않게 다른 사람을 고른다
fn other(screen_name: &str, rng: &mut Rng) -> User {
    let others: Vec<User> = USERS.iter().copied().filter(|(s, _)| *s != screen_name).collect();
    *rng.pick(&others)
}

#[derive(Default)]
struct RawOptions {
    reply_to: Option<String>,
    conversation_id: Option<String>,
    quoted: Option<Value>,
    retweet_of: Option<Value>,
}

fn raw_tweet(id: &str, (screen_name, name): User, text: &str, rng: &mut Rng, o: RawOptions) -> Value {
    // TS 의 객체 리터럴과 같은 순서로 난수를 쓴다
    let replies = rng.int(0, 30);
    let views = rng.int(50, 90_000);
    let mut legacy = Map::new();
    legacy.insert("id_str".into(), id.into());
    legacy.insert("full_text".into(), text.into());
    legacy.insert("entities".into(), json!({}));
    legacy.insert("conversation_id_str".into(), o.conversation_id.as_deref().unwrap_or(id).into());
    if let Some(to) = o.reply_to {
        legacy.insert("in_reply_to_screen_name".into(), to.into());
    }
    if let Some(orig) = o.retweet_of {
        legacy.insert("retweeted_status_result".into(), json!({ "result": orig }));
    }
    legacy.insert("reply_count".into(), replies.into());
    legacy.insert("retweet_count".into(), rng.int(0, 200).into());
    legacy.insert("quote_count".into(), rng.int(0, 20).into());
    legacy.insert("favorite_count".into(), rng.int(0, 2_000).into());
    legacy.insert("bookmark_count".into(), rng.int(0, 100).into());
    let mut raw = json!({
        "__typename": "Tweet",
        "rest_id": id,
        "core": { "user_results": { "result": { "core": { "screen_name": screen_name, "name": name } } } },
        "views": { "count": views.to_string() },
        "legacy": legacy,
    });
    if let Some(quoted) = o.quoted {
        raw["quoted_status_result"] = json!({ "result": quoted });
    }
    raw
}

fn author_of(raw: &Value) -> String {
    raw["core"]["user_results"]["result"]["core"]["screen_name"].as_str().unwrap_or_default().to_owned()
}

fn instructions(raws: Vec<Value>) -> Value {
    let entries: Vec<Value> = raws
        .into_iter()
        .map(|raw| {
            let id = raw["rest_id"].as_str().unwrap_or_default().to_owned();
            json!({ "entryId": format!("tweet-{id}"), "content": { "itemContent": { "tweet_results": { "result": raw } } } })
        })
        .collect();
    json!([{ "type": "TimelineAddEntries", "entries": entries }])
}

pub fn home_body(raws: Vec<Value>) -> Value {
    json!({ "data": { "home": { "home_timeline_urt": { "instructions": instructions(raws) } } } })
}
pub fn profile_body(raws: Vec<Value>) -> Value {
    json!({ "data": { "user": { "result": { "timeline_v2": { "timeline": { "instructions": instructions(raws) } } } } } })
}
pub fn detail_body(raws: Vec<Value>) -> Value {
    json!({ "data": { "threaded_conversation_with_injections_v2": { "instructions": instructions(raws) } } })
}

/// 합성 타임라인. 시드가 같으면 같은 트윗이 같은 순서로 나온다
pub struct DemoData {
    rng: Rng,
    seq: u32,
    /// 만든 트윗 원본 (상세를 열 때 다시 쓴다)
    by_id: HashMap<String, Value>,
    /// 답글로 만든 트윗의 원글
    parent_of: HashMap<String, String>,
    /// 목록마다 가장 오래된 트윗의 시각. 더 불러오면 그보다 과거 트윗을 만든다
    oldest: HashMap<String, i64>,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl DemoData {
    pub fn new(seed: u32, now: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        DemoData {
            rng: Rng::new(seed),
            seq: 0,
            by_id: HashMap::new(),
            parent_of: HashMap::new(),
            oldest: HashMap::new(),
            now: Box::new(now),
        }
    }

    fn next_id(&mut self, ms: i64) -> String {
        self.seq += 1;
        snowflake(ms, self.seq)
    }

    fn make(&mut self, ms: i64, author: Option<User>) -> Value {
        let author = author.unwrap_or_else(|| *self.rng.pick(&USERS));
        let r = self.rng.float();
        let id = self.next_id(ms);
        let raw = if r < 0.12 {
            // 리트윗: 다른 사람 글을 조금 전에 쓴 것으로
            let back = 60_000 * self.rng.int(5, 120);
            let orig_id = self.next_id(ms - back);
            let (who, text) = (*self.rng.pick(&USERS), *self.rng.pick(&TEXTS));
            let orig = raw_tweet(&orig_id, who, text, &mut self.rng, RawOptions::default());
            self.by_id.insert(orig_id, orig.clone());
            let text = format!("RT: {text}");
            raw_tweet(&id, author, &text, &mut self.rng, RawOptions { retweet_of: Some(orig), ..Default::default() })
        } else if r < 0.22 {
            let back = 60_000 * self.rng.int(10, 300);
            let quoted_id = self.next_id(ms - back);
            let (who, text) = (*self.rng.pick(&USERS), *self.rng.pick(&TEXTS));
            let quoted = raw_tweet(&quoted_id, who, text, &mut self.rng, RawOptions::default());
            let reply = *self.rng.pick(&REPLIES);
            raw_tweet(&id, author, reply, &mut self.rng, RawOptions { quoted: Some(quoted), ..Default::default() })
        } else if r < 0.32 {
            // 답글: 상세에서 in_reply_to 로 원글이 보인다
            let parent_author = other(author.0, &mut self.rng);
            let back = 60_000 * self.rng.int(3, 60);
            let parent_id = self.next_id(ms - back);
            let text = *self.rng.pick(&TEXTS);
            let parent = raw_tweet(&parent_id, parent_author, text, &mut self.rng, RawOptions::default());
            self.by_id.insert(parent_id.clone(), parent);
            let text = format!("@{} {}", parent_author.0, self.rng.pick(&REPLIES));
            self.parent_of.insert(id.clone(), parent_id.clone());
            raw_tweet(
                &id,
                author,
                &text,
                &mut self.rng,
                RawOptions {
                    reply_to: Some(parent_author.0.into()),
                    conversation_id: Some(parent_id),
                    ..Default::default()
                },
            )
        } else {
            let text = *self.rng.pick(&TEXTS);
            raw_tweet(&id, author, text, &mut self.rng, RawOptions::default())
        };
        self.by_id.insert(id, raw.clone());
        raw
    }

    /// key 목록의 다음(더 과거) 페이지
    pub fn page(&mut self, key: &str, size: usize, author: Option<User>) -> Vec<Value> {
        let mut at = self.oldest.get(key).copied().unwrap_or_else(|| (self.now)());
        let mut raws = Vec::with_capacity(size);
        for _ in 0..size {
            at -= 60_000 * self.rng.int(GAP_MINUTES.0, GAP_MINUTES.1) + self.rng.int(0, 59_999);
            raws.push(self.make(at, author));
        }
        self.oldest.insert(key.into(), at);
        raws
    }

    /// 새로고침: 지금 시각 근처의 새 트윗 몇 개
    pub fn fresh(&mut self) -> Vec<Value> {
        let now = (self.now)();
        let n = self.rng.int(1, 3);
        (0..n)
            .map(|i| {
                let back = i * self.rng.int(5_000, 60_000);
                self.make(now - back, None)
            })
            .collect()
    }

    /// 상세 응답의 트윗들: [원글…, 이 트윗, 답글…]
    pub fn conversation(&mut self, id: &str) -> Vec<Value> {
        let Some(focal) = self.by_id.get(id).cloned() else { return vec![] };
        let parent = self.parent_of.get(id).and_then(|p| self.by_id.get(p)).cloned();
        let conversation_id =
            focal["legacy"]["conversation_id_str"].as_str().map_or_else(|| id.to_owned(), str::to_owned);
        let screen_name = author_of(&focal);
        let focal_ms = (id.parse::<u64>().unwrap_or(0) >> 22) as i64 + TWITTER_EPOCH_MS;
        // 답글 시각: 이 트윗과 지금 사이에 흩어 놓고 오래된 것부터
        let span = 1.max((self.now)() - focal_ms);
        let n = self.rng.int(0, 5);
        let mut times: Vec<i64> = (0..n).map(|_| focal_ms + (self.rng.float() * span as f64).floor() as i64).collect();
        times.sort_unstable();
        let mut raws: Vec<Value> = parent.into_iter().collect();
        raws.push(focal);
        for ms in times {
            let reply_id = self.next_id(ms);
            let who = other(&screen_name, &mut self.rng);
            let text = format!("@{screen_name} {}", self.rng.pick(&REPLIES));
            raws.push(raw_tweet(
                &reply_id,
                who,
                &text,
                &mut self.rng,
                RawOptions {
                    reply_to: Some(screen_name.clone()),
                    conversation_id: Some(conversation_id.clone()),
                    ..Default::default()
                },
            ));
        }
        raws
    }

    /// 이 아이디가 데모에 있는 사람이면 (아이디, 이름)
    pub fn user(&self, screen_name: &str) -> Option<User> {
        USERS.iter().copied().find(|(s, _)| s.eq_ignore_ascii_case(screen_name))
    }
}

/// 실제 브라우저 대신 쓰는 가짜 x.com. delay 로 응답이 오는 데 걸리는 시간을 흉내 낸다
pub struct DemoBackend {
    data: DemoData,
    delay: Duration,
    events: UnboundedSender<Event>,
    pages: HashMap<String, usize>,
    loaded: HashSet<HomeTab>,
    tab: HomeTab,
    profile_name: String,
}

impl DemoBackend {
    pub fn new(seed: u32, delay: Duration, events: UnboundedSender<Event>) -> Self {
        DemoBackend {
            data: DemoData::new(seed, now_ms),
            delay,
            events,
            pages: HashMap::new(),
            loaded: HashSet::new(),
            tab: HomeTab::ForYou,
            profile_name: String::new(),
        }
    }

    async fn sleep(&self) {
        tokio::time::sleep(self.delay).await;
    }

    fn ingest_page(&mut self, tab: HomeTab) -> Outcome {
        let pages = self.pages.entry(tab.label().into()).or_default();
        if *pages >= MAX_PAGES {
            return Outcome::Pages(0);
        }
        *pages += 1;
        self.loaded.insert(tab);
        let body = home_body(self.data.page(tab.label(), PAGE_SIZE, None));
        let _ = self.events.send(Event::Home { tab, body });
        Outcome::Pages(1)
    }

    async fn profile(&mut self, screen_name: &str) -> Outcome {
        self.sleep().await;
        self.profile_name = screen_name.to_owned();
        // 데모에 없는 사람: 비공개·없는 계정처럼
        let Some(user) = self.data.user(screen_name) else { return Outcome::Pages(0) };
        let key = format!("@{}", user.0);
        self.pages.insert(key.clone(), 1);
        let body = profile_body(self.data.page(&key, PROFILE_PAGE_SIZE, Some(user)));
        let _ = self.events.send(Event::Profile { name: screen_name.to_owned(), body });
        Outcome::Pages(1)
    }

    async fn more_profile(&mut self) -> Outcome {
        self.sleep().await;
        let Some(user) = self.data.user(&self.profile_name) else { return Outcome::Pages(0) };
        let key = format!("@{}", user.0);
        let pages = self.pages.entry(key.clone()).or_default();
        if *pages >= MAX_PROFILE_PAGES {
            return Outcome::Pages(0);
        }
        *pages += 1;
        let body = profile_body(self.data.page(&key, PROFILE_PAGE_SIZE, Some(user)));
        let _ = self.events.send(Event::Profile { name: self.profile_name.clone(), body });
        Outcome::Pages(1)
    }
}

impl Backend for DemoBackend {
    async fn start(&mut self) -> Result<Option<HomeTab>, String> {
        // 실제로도 연결되자마자 첫 페이지가 온다
        tokio::time::sleep(self.delay.min(Duration::from_millis(300))).await;
        self.ingest_page(self.tab);
        Ok(Some(self.tab))
    }

    async fn handle(&mut self, command: Command) -> Result<Outcome, String> {
        Ok(match command {
            Command::More => {
                self.sleep().await;
                self.ingest_page(self.tab)
            }
            Command::Refresh { profile: Some(name) } => self.profile(&name).await,
            Command::Refresh { profile: None } => {
                self.sleep().await;
                let body = home_body(self.data.fresh());
                let _ = self.events.send(Event::Home { tab: self.tab, body });
                Outcome::Done
            }
            Command::SwitchTab(tab) => {
                self.sleep().await;
                self.tab = tab;
                // 실제 x.com 처럼 처음 열 때만 응답이 오고, 다시 돌아오면 캐시를 쓴다
                if self.loaded.contains(&tab) { Outcome::Pages(0) } else { self.ingest_page(tab) }
            }
            Command::Detail { id, .. } => {
                self.sleep().await;
                Outcome::Body(detail_body(self.data.conversation(&id)))
            }
            Command::Profile(name) => self.profile(&name).await,
            Command::MoreProfile(name) => {
                if !self.profile_name.eq_ignore_ascii_case(&name) {
                    self.profile(&name).await;
                }
                self.more_profile().await
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_conversation, parse_timeline};

    const NOW: i64 = 1_795_780_800_000; // 2026-11-27T12:00:00Z

    #[test]
    fn timeline_parses_goes_back_in_time_and_more_is_older() {
        let mut data = DemoData::new(1, || NOW);
        let first = parse_timeline(&home_body(data.page("for-you", PAGE_SIZE, None)));
        assert_eq!(first.len(), PAGE_SIZE);
        // 리트윗은 원글 시각이라 빼고 본다
        let own: Vec<_> = first.iter().filter(|t| t.retweeted_by.is_none()).collect();
        assert!(own.windows(2).all(|w| w[0].created_at > w[1].created_at));
        assert!(own.iter().all(|t| t.created_at < NOW));
        let older = parse_timeline(&home_body(data.page("for-you", PAGE_SIZE, None)));
        let oldest_first = own.last().unwrap().created_at;
        assert!(older.iter().filter(|t| t.retweeted_by.is_none()).all(|t| t.created_at < oldest_first));
    }

    #[test]
    fn conversation_replies_same_thread_and_parent_as_in_reply_to() {
        let mut data = DemoData::new(3, || NOW);
        let tweets = parse_timeline(&home_body(data.page("for-you", PAGE_SIZE, None)));
        for t in &tweets {
            let c = parse_conversation(&detail_body(data.conversation(&t.id)), &t.id);
            let focal = c.focal.expect("focal");
            assert_eq!(focal.id, t.id);
            for r in &c.replies {
                assert_eq!(r.reply_to.as_deref(), Some(focal.author.screen_name.as_str()));
                assert_ne!(Some(r.author.screen_name.as_str()), r.reply_to.as_deref()); // 자기 글에 자기 답글 없음
                assert_eq!(r.conversation_id, focal.conversation_id);
            }
            let times: Vec<_> = c.replies.iter().map(|r| r.created_at).collect();
            assert!(times.is_sorted());
            assert!(times.iter().all(|&ms| ms >= focal.created_at && ms <= NOW));
            if t.reply_to.is_some() && t.retweeted_by.is_none() {
                assert_eq!(c.parents.first().map(|p| &p.author.screen_name), t.reply_to.as_ref());
            }
        }
    }

    #[tokio::test]
    async fn backend_first_page_more_has_an_end_following_answers_once() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut b = DemoBackend::new(1, Duration::ZERO, tx);
        assert_eq!(b.start().await, Ok(Some(HomeTab::ForYou)));
        assert!(matches!(rx.try_recv(), Ok(Event::Home { tab: HomeTab::ForYou, .. })));
        for _ in 1..MAX_PAGES {
            assert_eq!(b.handle(Command::More).await, Ok(Outcome::Pages(1)));
        }
        assert_eq!(b.handle(Command::More).await, Ok(Outcome::Pages(0)));
        assert_eq!(b.handle(Command::SwitchTab(HomeTab::Following)).await, Ok(Outcome::Pages(1)));
        assert_eq!(b.handle(Command::SwitchTab(HomeTab::ForYou)).await, Ok(Outcome::Pages(0)));
        assert_eq!(b.handle(Command::SwitchTab(HomeTab::Following)).await, Ok(Outcome::Pages(0)));
        assert_eq!(b.handle(Command::Profile("nobody".into())).await, Ok(Outcome::Pages(0)));
        assert_eq!(b.handle(Command::Profile("ALICE".into())).await, Ok(Outcome::Pages(1)));
        while let Ok(e) = rx.try_recv() {
            if let Event::Profile { body, .. } = e {
                let tweets = parse_timeline(&body);
                assert!(
                    tweets
                        .iter()
                        .all(|t| t.author.screen_name == "alice" || t.retweeted_by.as_deref() == Some("alice"))
                );
            }
        }
    }
}
