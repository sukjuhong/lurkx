//! 터미널 없이 키·이벤트를 넣고, 보낸 Command 와 그려질 줄을 본다
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::demo::{DemoData, detail_body, home_body, profile_body};

const NOW: i64 = 1_795_780_800_000;

fn app(welcome: bool) -> (App, UnboundedReceiver<Command>) {
    let (tx, rx) = unbounded_channel();
    let dir = std::env::temp_dir().join(format!(
        "lurkx-app-test-{}-{}",
        std::process::id(),
        Rng::from_time().int(0, 1 << 30)
    ));
    let options = Options { dump: false, demo: true, idle_seconds: 0, data_dir: dir, welcome };
    // 상태 표시줄 메시지가 잘리지 않게 넓게 (80칸에서는 긴 메시지가 잘린다)
    let mut app = App::new(options, tx, 160, 24);
    app.open_url = |_| true;
    (app, rx)
}

/// 연결하고 데모 첫 페이지를 받은 상태
fn connected() -> (App, UnboundedReceiver<Command>, DemoData) {
    let (mut app, rx) = app(false);
    let mut data = DemoData::new(1, || NOW);
    app.on_event(Event::Home { tab: HomeTab::ForYou, body: home_body(data.page("for-you", 20, None)) });
    app.on_event(Event::Connected(Some(HomeTab::ForYou)));
    (app, rx, data)
}

fn text(line: &Line) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn screen_text(app: &mut App) -> (Vec<String>, String) {
    let s = app.view();
    (s.lines.iter().map(text).collect(), s.status.as_ref().map(text).unwrap_or_default())
}

fn keys(app: &mut App, keys: &[&str]) {
    for k in keys {
        app.on_key(k);
    }
}

/// 다음 요청을 보낼 수 있게 마지막 요청 시각을 1.5초 전으로 돌린다
fn skip_interval(app: &mut App) {
    if let Some(last) = app.last_action.as_mut() {
        *last -= MIN_ACTION_INTERVAL;
    }
    if app.dispatch_at.is_some() {
        app.dispatch_at = Some(Instant::now());
    }
    app.on_tick(Instant::now());
}

#[test]
fn idle_seconds_default_off_invalid() {
    assert_eq!(idle_seconds(None), 60);
    assert_eq!(idle_seconds(Some("0")), 0);
    assert_eq!(idle_seconds(Some("30")), 30);
    assert_eq!(idle_seconds(Some("abc")), 60);
    assert_eq!(idle_seconds(Some("-5")), 60);
}

#[test]
fn feed_shows_tweets_selected_reversed_and_status() {
    let (mut app, _rx, _) = connected();
    let s = app.view();
    assert_eq!(s.lines.len(), 23);
    let first = &s.lines[0];
    assert!(first.spans[0].style.add_modifier.contains(Modifier::REVERSED));
    assert_eq!(display_width(&text(first)), 160);
    let status = text(s.status.as_ref().unwrap());
    assert!(status.starts_with(" feed-worker.log [for-you] 1/20 — "), "{status}");
    assert!(status.contains("demo mode"), "{status}");
    assert!(status.ends_with("j/k enter f:tab ?:help "), "{status}");
    assert_eq!(display_width(&status), 160);
    keys(&mut app, &["j", "j"]);
    assert!(screen_text(&mut app).1.contains(" 3/20 "));
}

#[test]
fn requests_go_one_at_a_time_at_least_1_5s_apart() {
    let (mut app, mut rx, _) = connected();
    keys(&mut app, &["G", "j"]); // 끝에서 j → 더 불러오기
    assert_eq!(rx.try_recv(), Ok(Command::More));
    keys(&mut app, &["m", "r"]); // 같은 종류는 한 번만, 앞의 것이 끝나야 다음
    assert!(rx.try_recv().is_err());
    app.on_event(Event::Done(Ok(Outcome::Pages(1))));
    assert!(screen_text(&mut app).1.contains("loaded 0 more tweets"));
    // 1.5초가 지나지 않았으면 기다린다
    assert!(rx.try_recv().is_err());
    assert!(app.dispatch_at.is_some_and(|t| t > Instant::now() + Duration::from_millis(1000)));
    skip_interval(&mut app);
    assert_eq!(rx.try_recv(), Ok(Command::Refresh { profile: None }));
    app.on_event(Event::Done(Ok(Outcome::Done)));
    assert!(screen_text(&mut app).1.contains("refreshed"));
}

#[test]
fn no_requests_before_connected() {
    let (mut app, mut rx) = app(false);
    keys(&mut app, &["m", "r", "f"]);
    assert!(rx.try_recv().is_err());
}

#[test]
fn spinner_runs_while_a_request_is_pending() {
    let (mut app, _rx, _) = connected();
    app.on_key("m");
    let before = screen_text(&mut app).1;
    assert!(before.contains("— ⠋ fetching next page"), "{before}");
    app.spinner_next = Some(Instant::now());
    app.on_tick(Instant::now());
    assert!(screen_text(&mut app).1.contains("— ⠙ "));
    app.on_event(Event::Done(Ok(Outcome::Pages(0))));
    assert!(screen_text(&mut app).1.contains("— no next page received in"));
    assert!(app.spinner_next.is_none());
}

#[test]
fn tab_switch_shows_at_once_and_clicks_once_for_latest_tab() {
    let (mut app, mut rx, _) = connected();
    app.on_key("f");
    assert_eq!(rx.try_recv(), Ok(Command::SwitchTab(HomeTab::Following)));
    assert!(screen_text(&mut app).1.contains("[following] 0/0"));
    // 클릭하는 사이에 다시 f: 끝난 뒤 한 번 더 맞춘다
    app.on_key("f");
    app.on_event(Event::Done(Ok(Outcome::Pages(1))));
    skip_interval(&mut app);
    assert_eq!(rx.try_recv(), Ok(Command::SwitchTab(HomeTab::ForYou)));
    app.on_event(Event::Done(Ok(Outcome::Pages(0))));
    assert!(screen_text(&mut app).1.contains("switched to for-you"));
    // 실패하면 화면 탭도 되돌린다
    skip_interval(&mut app);
    app.on_key("f");
    assert_eq!(rx.try_recv(), Ok(Command::SwitchTab(HomeTab::Following)));
    app.on_event(Event::Done(Err("click failed\nstack".into())));
    let status = screen_text(&mut app).1;
    assert!(status.contains("[for-you]") && status.contains("WARN: click failed"), "{status}");
}

#[test]
fn detail_loads_replies_and_follows_thread_with_back() {
    let (mut app, mut rx, mut data) = connected();
    app.on_key("enter");
    let id = app.for_you.tweets[0].id.clone();
    assert!(matches!(rx.try_recv(), Ok(Command::Detail { id: got, .. }) if got == id));
    let (lines, status) = screen_text(&mut app);
    assert_eq!(lines[0], format!("event.id    {id}"));
    assert!(lines.iter().any(|l| l == "    loading…"));
    assert!(status.starts_with(" ‹ back event "), "{status}");
    // 답글이 있는 대화를 찾아 응답으로 넣는다
    let mut body = detail_body(data.conversation(&id));
    while parse_conversation(&body, &id).replies.is_empty() {
        body = detail_body(data.conversation(&id));
    }
    app.on_event(Event::Done(Ok(Outcome::Body(body))));
    assert!(!screen_text(&mut app).0.iter().any(|l| l.contains("loading…")));
    app.on_key("enter");
    assert!(screen_text(&mut app).1.contains("select a reply with ] / [ first"));
    app.on_key("]");
    let s = app.view();
    assert!(s.lines.iter().any(|l| l.spans.iter().any(|sp| sp.style.add_modifier.contains(Modifier::REVERSED))));
    skip_interval(&mut app);
    app.on_key("enter");
    assert!(matches!(rx.try_recv(), Ok(Command::Detail { .. })));
    assert!(screen_text(&mut app).1.contains("depth=2"));
    app.on_key("q");
    assert_eq!(screen_text(&mut app).0[0], format!("event.id    {id}"));
    app.on_key("q");
    assert!(screen_text(&mut app).1.starts_with(" feed-worker.log"));
    // 한 번 받은 상세는 다시 요청하지 않는다
    skip_interval(&mut app);
    app.on_key("enter");
    assert!(rx.try_recv().is_err());
}

#[test]
fn clicks_select_then_open_hints_and_back() {
    let (mut app, _rx, _) = connected();
    app.view();
    let second = app.row_tweet.iter().position(|&i| i == 1).unwrap() as u16;
    app.on_key(&format!("click:5:{}", second + 1));
    assert_eq!(app.for_you.selected, 1);
    app.on_key(&format!("click:5:{}", second + 1));
    assert_eq!(app.mode, Mode::Detail);
    app.view();
    // 왼쪽 아래 ‹ back
    app.on_key("click:2:24");
    assert_eq!(app.mode, Mode::Feed);
    // 상태 표시줄 ?:help
    let (_, status) = screen_text(&mut app);
    let col = status.chars().count() - "?:help ".chars().count();
    app.on_key(&format!("click:{}:24", col + 1));
    assert_eq!(app.mode, Mode::Help);
    // 마우스 뒤로 버튼은 홈 목록에서는 아무것도 하지 않는다
    app.on_key("q");
    app.on_key("mouseback");
    assert!(!app.quit);
}

#[test]
fn search_input_highlight_and_next() {
    let (mut app, _rx, _) = connected();
    keys(&mut app, &["/", "t", "h", "e"]);
    let status = screen_text(&mut app).1;
    assert!(status.starts_with("/the "), "{status}");
    app.on_key("enter");
    let status = screen_text(&mut app).1;
    assert!(status.contains("/the 1/"), "{status}");
    let s = app.view();
    assert!(s.lines.iter().flat_map(|l| &l.spans).any(|sp| sp.style.add_modifier.contains(Modifier::UNDERLINED)));
    app.on_key("n");
    assert!(screen_text(&mut app).1.contains("/the 2/"));
    // 입력줄에서 b 는 글자, 빈 줄에서 backspace 는 취소
    keys(&mut app, &["/", "b"]);
    assert!(!app.boss);
    keys(&mut app, &["backspace", "backspace"]);
    assert!(app.input.is_none());
}

#[test]
fn profile_open_more_and_back_home() {
    let (mut app, mut rx, mut data) = connected();
    keys(&mut app, &["@", "a", "l", "i", "c", "e", "enter"]);
    assert_eq!(rx.try_recv(), Ok(Command::Profile("alice".into())));
    let user = data.user("alice");
    app.on_event(Event::Profile { name: "alice".into(), body: profile_body(data.page("@alice", 12, user)) });
    app.on_event(Event::Done(Ok(Outcome::Pages(1))));
    let status = screen_text(&mut app).1;
    assert!(status.contains("[@alice] 1/12") && status.ends_with("q:home ?:help "), "{status}");
    skip_interval(&mut app);
    app.on_key("m");
    assert_eq!(rx.try_recv(), Ok(Command::MoreProfile("alice".into())));
    app.on_event(Event::Done(Ok(Outcome::Pages(0))));
    app.on_key("f");
    assert!(screen_text(&mut app).1.contains("q: back to home timeline first"));
    app.on_key("q");
    assert!(screen_text(&mut app).1.contains("[for-you]"));
    // 한 번 받은 사람은 요청 없이
    skip_interval(&mut app);
    keys(&mut app, &["@", "A", "L", "I", "C", "E", "enter"]);
    assert!(rx.try_recv().is_err());
    keys(&mut app, &["q", "@", "-", "enter"]);
    assert!(screen_text(&mut app).1.contains("WARN: invalid id: -"));
}

#[test]
fn boss_key_hides_everything_and_ignores_keys() {
    let (mut app, mut rx, _) = connected();
    app.on_key("b");
    let s = app.view();
    assert!(s.status.is_none());
    assert_eq!(s.lines.len(), 24);
    let last = text(&s.lines[23]);
    assert!(last.contains("[http-worker-") || last.contains("[scheduler]"), "{last}");
    keys(&mut app, &["enter", "m", "q"]);
    assert!(rx.try_recv().is_err() && !app.quit);
    app.on_tick(app.boss_next.unwrap());
    app.on_key("esc");
    assert!(!app.boss);
}

#[test]
fn idle_switches_to_boss() {
    let (mut app, _rx, _) = connected();
    app.idle_deadline = Some(Instant::now());
    app.on_tick(Instant::now());
    assert!(app.boss);
}

#[test]
fn help_opens_at_current_section_and_closes() {
    let (mut app, _rx, _) = connected();
    app.on_key("?");
    let (lines, status) = screen_text(&mut app);
    assert!(lines[0].starts_with("FEED-WORKER(1)"));
    assert!(status.contains("Manual page feed-worker(1)") && status.starts_with(" ‹ back "), "{status}");
    app.on_key("q");
    app.on_key("enter");
    app.on_key("?");
    assert!(screen_text(&mut app).0[1].contains("DETAIL"));
    app.on_key("?");
    assert_eq!(app.mode, Mode::Detail);
}

#[test]
fn welcome_waits_for_enter_and_records() {
    let (mut app, _rx) = app(true);
    assert!(!app.ready());
    let (lines, status) = screen_text(&mut app);
    assert!(lines[0].starts_with("FEED-WORKER(7)"));
    assert!(status.ends_with("enter:continue q:quit ") && !status.contains("back"), "{status}");
    keys(&mut app, &["?", "mouseback", "j"]);
    assert_eq!(app.mode, Mode::Welcome);
    app.on_key("enter");
    assert!(app.ready() && crate::welcome::welcome_seen(&app.options.data_dir));
    let _ = std::fs::remove_dir_all(&app.options.data_dir);
}

#[test]
fn detail_key_split() {
    assert_eq!(split_key("event.id    5"), Some(("event.id    ", "5")));
    assert_eq!(split_key("quoted:     @q"), Some(("quoted:     ", "@q")));
    assert_eq!(split_key("message:"), None);
    assert_eq!(split_key("    body"), None);
}

/// 사진 두 장 달린 트윗의 상세를 연 상태
fn detail_with_photos(image: ImageProtocol) -> App {
    let (mut app, _rx, _data) = connected();
    app.image = image;
    let mut t = crate::render::tests::tweet("900", "alice", "two photos");
    t.media = ["A", "B"]
        .iter()
        .map(|n| Media {
            kind: MediaType::Photo,
            url: format!("https://pbs.twimg.com/media/{n}.jpg"),
            link: format!("https://x.com/alice/status/900/photo/{n}"),
            width: Some(1200),
            height: Some(600),
        })
        .collect();
    t.media_count = 2;
    app.open_detail(t);
    app
}

#[test]
fn thumbnails_toggle_and_mark_spots() {
    let mut app = detail_with_photos(ImageProtocol::Iterm);
    // 두 장이 다 보이게 길게
    app.rows = 60;
    let s = app.view();
    assert!(s.images.is_empty());
    assert!(text(s.status.as_ref().unwrap()).contains("p:show photos"));

    keys(&mut app, &["p"]);
    let s = app.view();
    assert!(text(s.status.as_ref().unwrap()).contains("p:hide photos"));
    // 가로로 긴 사진 (1200x600): 24칸 x 6줄, 들여쓰기 4칸, 두 번째는 첫 번째 아래
    let urls: Vec<_> = s.images.iter().map(|i| (i.url.as_str(), i.col, i.cols, i.rows, i.report_errors)).collect();
    assert_eq!(
        urls,
        [
            ("https://pbs.twimg.com/media/A?format=jpg&name=240x240", THUMB_INDENT, 24, 6, false),
            ("https://pbs.twimg.com/media/B?format=jpg&name=240x240", THUMB_INDENT, 24, 6, false),
        ]
    );
    assert!(s.images[1].row >= s.images[0].row + THUMB_ROWS as u16);
    // 미리보기 자리는 빈 줄
    assert!(s.lines[s.images[0].row as usize].spans.iter().all(|sp| sp.content.is_empty()));

    keys(&mut app, &["p"]);
    assert!(app.view().images.is_empty());
}

#[test]
fn thumbnail_cut_by_screen_edge_shows_hint() {
    let mut app = detail_with_photos(ImageProtocol::Kitty);
    app.rows = 10;
    keys(&mut app, &["p"]);
    let (lines, _) = screen_text(&mut app);
    let s = app.view();
    // 화면 안에 통째로 들어오는 것만 그린다
    for spot in &s.images {
        assert!(spot.row as usize + THUMB_ROWS <= app.list_height());
        assert!(spot.url.contains("format=png"));
    }
    assert!(lines.iter().any(|l| l.contains("[preview — scroll to show]")) || s.images.len() == 2, "{lines:?}");
}

#[test]
fn thumbnails_need_an_image_terminal() {
    let mut app = detail_with_photos(ImageProtocol::None);
    keys(&mut app, &["p"]);
    assert!(app.view().images.is_empty());
    assert!(screen_text(&mut app).1.contains("this terminal can't draw images"));
}

#[test]
fn photo_screen_draws_full_size_image() {
    let mut app = detail_with_photos(ImageProtocol::Iterm);
    keys(&mut app, &["P"]);
    let s = app.view();
    assert_eq!(text(&s.lines[0]), "loading image…");
    let spot = &s.images[0];
    assert_eq!(spot.url, "https://pbs.twimg.com/media/A?format=jpg&name=medium");
    assert_eq!((spot.row, spot.col, spot.report_errors), (0, 0, true));
    // 160x23 안에 2:1 사진 (칸은 세로가 2배라 줄 수 = 칸 수 / 4) → 160칸이면 40줄이라 세로 23줄에 맞춰 92칸
    assert_eq!((spot.cols, spot.rows), (92, 23));
    keys(&mut app, &["l"]);
    assert!(app.view().images[0].url.contains("/B?"));

    let mut app = detail_with_photos(ImageProtocol::None);
    keys(&mut app, &["P"]);
    let s = app.view();
    assert!(s.images.is_empty());
    assert!(text(&s.lines[0]).contains("can't draw images"));
}
