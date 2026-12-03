//! 터미널 화면의 상태와 키 처리. less·tig 처럼 대체 화면(alternate screen)을 통째로 그린다.
//!   feed    — 트윗 목록. j/k 로 고르고 Enter 로 상세
//!   detail  — 트윗 하나를 로그 이벤트처럼 펼쳐 보기 + 답글
//!   photo   — 첨부 사진을 터미널에 그리기 (지원하는 터미널만)
//!   welcome — 첫 실행 안내 (계정 잠김 위험·기본 키). Enter 로 확인하면 다시 안 나온다
//!   boss    — 어느 화면에서든 b/Esc: 가짜 서버 로그. 다시 누르면 하던 화면으로
//! 색은 쓰지 않고 흐리게/굵게/반전/밑줄만 쓴다.
//!
//! 터미널·시간·x.com 과 직접 닿지 않는다: 키와 이벤트를 받아 상태를 바꾸고, view() 로 그릴 줄을 내놓고,
//! x.com 에 요청할 일은 Command 로 보낸다. 그래서 터미널 없이 테스트할 수 있다 (main.rs 가 실제 터미널과 잇는다).
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::boss::fake_log_line;
use crate::help::{HelpSection, help_view};
use crate::image::{ImageProtocol, fit_cells, image_url};
use crate::keys::{hint_key_at, parse_click};
use crate::parse::{parse_conversation, parse_timeline};
use crate::render::{
    DetailView, Replies, clean_text, detail_view, format_timestamp, now_ms, parse_thumb_mark, tweet_block,
};
use crate::rng::Rng;
use crate::search::{find_match, highlight, match_position};
use crate::store::Timeline;
use crate::tweet::{Media, MediaType, Tweet};
use crate::watcher::{Command, Event, HomeTab, Outcome};
use crate::welcome::{mark_welcome_seen, welcome_view};
use crate::width::{display_width, pad_width, truncate_width, wrap};

/// 키를 연타해도 사람 속도 이상으로 x.com 에 요청이 나가지 않게
pub const MIN_ACTION_INTERVAL: Duration = Duration::from_millis(1500);
const HALF_PAGE_TWEETS: i64 = 5;
/// x.com 요청이 진행되는 동안 상태 표시줄에 돌리는 스피너 (npm 등 CLI 도구가 쓰는 점자 스피너)
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const SPINNER_INTERVAL: Duration = Duration::from_millis(100);
const WHEEL_LINES: i64 = 3;
/// 상태 표시줄 왼쪽 끝의 뒤로 안내. 트랙패드에는 뒤로 버튼이 없어서 마우스로 돌아갈 곳을 눈에 보이게 둔다
const BACK_HINT: &str = " ‹ back ";
/// 이 시간 동안 입력이 없으면 보스 화면으로 (TL_IDLE_SECONDS, 0 이면 끔)
const DEFAULT_IDLE_SECONDS: u64 = 60;

pub fn idle_seconds(raw: Option<&str>) -> u64 {
    match raw.map(str::trim) {
        None | Some("") => DEFAULT_IDLE_SECONDS,
        Some(s) => {
            s.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).map_or(DEFAULT_IDLE_SECONDS, |n| n as u64)
        }
    }
}

fn dim(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), Style::new().add_modifier(Modifier::DIM))
}
fn bold(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), Style::new().add_modifier(Modifier::BOLD))
}
fn reverse(s: impl Into<String>) -> Span<'static> {
    Span::styled(s.into(), Style::new().add_modifier(Modifier::REVERSED))
}

/// 검색 일치 부분은 밑줄 (바깥 스타일은 유지)
fn marked(line: &str, query: &str, base: Style) -> Line<'static> {
    let spans: Vec<Span<'static>> = if query.is_empty() {
        vec![Span::styled(line.to_owned(), base)]
    } else {
        highlight(line, query)
            .into_iter()
            .map(|(s, hit)| {
                Span::styled(s.to_owned(), if hit { base.add_modifier(Modifier::UNDERLINED) } else { base })
            })
            .collect()
    };
    Line::from(spans)
}

/// 긴 로그 줄은 폭에 맞춰 접고, 이어지는 줄은 들여 쓴다
fn wrap_log(line: &str, width: usize) -> Vec<String> {
    let mut lines = wrap(line, width).into_iter();
    let first = lines.next().unwrap_or_default();
    let mut out = vec![first];
    for l in lines {
        out.extend(wrap(&l, width.saturating_sub(4)).into_iter().map(|x| format!("    {x}")));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Feed,
    Detail,
    Photo,
    Help,
    Welcome,
}

struct Detail {
    tweet: Tweet,
    parents: Vec<Tweet>,
    replies: Replies,
}

/// 답글로 들어갈 때 쌓아 두는 이전 상세 화면 상태. q 로 돌아오면 그대로 복원한다
struct DetailFrame {
    id: String,
    scroll: i64,
    selected: Option<usize>,
    thumbs: bool,
}

/// 어느 목록인지 (홈 탭 또는 사람)
#[derive(Debug, Clone, PartialEq)]
enum ListRef {
    Home(HomeTab),
    Profile(String),
}

/// x.com 에 요청이 나가는 일. 대기열에서 차례가 오면 그때의 상태로 Command 를 만든다
#[derive(Debug)]
enum Job {
    Profile {
        name: String,
    },
    More {
        list: ListRef,
        before: usize,
        started: Option<Instant>,
    },
    Refresh {
        profile: Option<String>,
    },
    /// 페이지 탭을 화면 탭에 맞춘다. 차례가 왔을 때의 화면 탭으로 한 번만 클릭한다
    SyncTab {
        target: Option<HomeTab>,
    },
    Detail {
        id: String,
        screen_name: String,
        retweeted_by: Option<String>,
    },
}

struct Queued {
    kind: String,
    job: Job,
}

struct Input {
    kind: char,
    text: String,
}

/// 그릴 화면: 본문 줄과 상태 표시줄 (None 이면 본문만으로 화면을 채운다)
pub struct Screen {
    pub lines: Vec<Line<'static>>,
    pub status: Option<Line<'static>>,
    /// 글자를 그린 뒤 그 위에 그릴 이미지 (그리기는 main 이 한다: 받아 오기·터미널 출력)
    pub images: Vec<ImageSpot>,
}

/// 화면의 row·col 칸에서 시작해 cols x rows 칸에 그릴 이미지
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSpot {
    pub url: String,
    pub row: u16,
    pub col: u16,
    pub cols: u16,
    pub rows: u16,
    /// 받지 못하면 상태 표시줄에 알린다 (미리보기는 조용히 넘어간다)
    pub report_errors: bool,
}

/// 상세의 첨부 미리보기 크기
pub const THUMB_MAX_COLS: u16 = 24;
pub const THUMB_ROWS: usize = 8;
pub const THUMB_INDENT: u16 = 4;

pub struct Options {
    pub dump: bool,
    pub demo: bool,
    pub idle_seconds: u64,
    pub data_dir: PathBuf,
    /// 첫 실행 안내를 먼저 보여줄지
    pub welcome: bool,
}

pub struct App {
    pub cols: u16,
    pub rows: u16,
    commands: UnboundedSender<Command>,
    options: Options,
    /// 바깥(main)에서 할 일: 그만두기, 다시 그리기
    pub quit: bool,
    pub dirty: bool,
    /// 브라우저로 열기 (테스트에서는 바꿔 끼운다)
    pub open_url: fn(&str) -> bool,
    /// 이 터미널이 이미지를 그리는 방식 (main 이 정한다)
    pub image: ImageProtocol,

    for_you: Timeline,
    following: Timeline,
    /// 화면에 보여주는 탭. f 를 누르면 바로 바뀐다
    tab: Option<HomeTab>,
    /// 숨은 Chrome 페이지에서 실제로 선택된 탭. 클릭이 끝나야 바뀐다
    page_tab: Option<HomeTab>,
    mode: Mode,
    boss: bool,
    boss_lines: Vec<String>,
    boss_next: Option<Instant>,
    connected: bool,
    status: String,
    details: HashMap<String, Detail>,
    /// 지금 보는 상세 (details 의 키)
    detail: Option<String>,
    detail_scroll: i64,
    /// 상세 화면에서 고른 답글·상위 트윗 (detail_view 의 blocks 위치)
    detail_selected: Option<usize>,
    detail_stack: Vec<DetailFrame>,
    photos: Vec<Media>,
    photo_index: usize,
    /// 상세에서 첨부 미리보기를 펼쳤는지 (p)
    thumbs: bool,
    /// ? 도움말: 닫으면 돌아갈 화면과 스크롤 위치
    help_return: Mode,
    help_scroll: i64,
    welcome_scroll: i64,
    /// 첫 실행 안내를 확인했는지 (확인해야 x.com 에 연결한다)
    ready: bool,
    queue: VecDeque<Queued>,
    in_flight: Option<Queued>,
    pending: HashSet<String>,
    last_action: Option<Instant>,
    dispatch_at: Option<Instant>,
    spinner_frame: usize,
    spinner_next: Option<Instant>,
    /// 목록이 비어 있을 때 대신 보여줄 안내 (로그인 대기 등). 줄마다 로그 줄 모양으로 그린다
    notice_lines: Option<Vec<String>>,
    notice_since: i64,
    /// 빈 목록의 'loading …' 줄에 찍을 시각 (다시 그릴 때마다 바뀌지 않게)
    loading_since: i64,
    /// 상태 표시줄 입력줄: / 검색어 또는 @ 아이디
    input: Option<Input>,
    /// 지금 보고 있는 사람의 아이디 (None 이면 홈 목록). 사람별 목록은 실행 중 기억한다
    view_profile: Option<String>,
    profiles: HashMap<String, Timeline>,
    /// 첫 페이지를 받은 사람
    profile_loaded: HashSet<String>,
    /// 마지막으로 실행한 검색어. 목록에서 일치 부분을 밑줄로 표시하고 n/N 에 쓴다
    query: String,
    /// 마우스 클릭용: 목록 화면의 줄마다 그려진 트윗 위치, 상태 표시줄 오른쪽 안내와 시작 칸
    row_tweet: Vec<usize>,
    hints: (usize, String),
    /// 상태 표시줄 왼쪽 ‹ back 의 폭 (0 이면 없음)
    back_width: usize,
    idle_deadline: Option<Instant>,
    rng: Rng,
}

fn open_in_browser(url: &str) -> bool {
    std::process::Command::new("open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

impl App {
    pub fn new(options: Options, commands: UnboundedSender<Command>, cols: u16, rows: u16) -> Self {
        let welcome = options.welcome;
        let mut app = App {
            cols,
            rows,
            commands,
            options,
            quit: false,
            dirty: true,
            open_url: open_in_browser,
            image: ImageProtocol::None,
            for_you: Timeline::default(),
            following: Timeline::default(),
            tab: None,
            page_tab: None,
            mode: if welcome { Mode::Welcome } else { Mode::Feed },
            boss: false,
            boss_lines: vec![],
            boss_next: None,
            connected: false,
            status: "starting feed worker".into(),
            details: HashMap::new(),
            detail: None,
            detail_scroll: 0,
            detail_selected: None,
            detail_stack: vec![],
            photos: vec![],
            photo_index: 0,
            thumbs: false,
            help_return: Mode::Feed,
            help_scroll: 0,
            welcome_scroll: 0,
            ready: !welcome,
            queue: VecDeque::new(),
            in_flight: None,
            pending: HashSet::new(),
            last_action: None,
            dispatch_at: None,
            spinner_frame: 0,
            spinner_next: None,
            notice_lines: None,
            notice_since: now_ms(),
            loading_since: now_ms(),
            input: None,
            view_profile: None,
            profiles: HashMap::new(),
            profile_loaded: HashSet::new(),
            query: String::new(),
            row_tweet: vec![],
            hints: (0, String::new()),
            back_width: 0,
            idle_deadline: None,
            rng: Rng::from_time(),
        };
        app.reset_idle();
        app
    }

    /// 첫 실행 안내를 확인했는지. 확인해야 x.com 에 연결한다
    pub fn ready(&self) -> bool {
        self.ready
    }

    // ── 데이터 받기 ─────────────────────────────────────────────────

    pub fn on_event(&mut self, event: Event) {
        match event {
            Event::Connected(tab) => {
                self.connected = true;
                if tab.is_some() {
                    self.tab = tab;
                    self.page_tab = tab;
                }
                self.system("connected", "INFO ");
                if self.options.demo {
                    self.system("demo mode: synthetic data, no connection to x.com", "INFO ");
                }
            }
            Event::Home { tab, body } => {
                self.dump(tab.operation(), &body);
                // X 는 마지막에 고른 탭을 기억하므로, 처음 받은 응답의 탭이 지금 탭이다
                self.tab.get_or_insert(tab);
                self.page_tab.get_or_insert(tab);
                if self.home_timeline(tab).add(parse_timeline(&body)) > 0 {
                    self.dirty = true;
                }
            }
            Event::Profile { name, body } => {
                self.dump("UserTweets", &body);
                if self.profile_timeline(&name).add(parse_timeline(&body)) > 0 {
                    self.dirty = true;
                }
            }
            Event::System { message, level } => self.system(&message, level),
            Event::Done(result) => self.on_done(result),
            Event::Notice(lines) => self.notice(lines),
        }
    }

    /// --dump: 원본 응답 저장. 타임라인·계정 정보가 들어 있다. 커밋 금지(.gitignore 처리됨)
    fn dump(&self, operation: &str, body: &Value) {
        if !self.options.dump {
            return;
        }
        let _ = std::fs::create_dir_all(".dump").and_then(|()| {
            let text = serde_json::to_string_pretty(body).unwrap_or_default();
            std::fs::write(format!(".dump/{}-{operation}.json", now_ms()), text)
        });
    }

    /// 목록이 비어 있을 때 보여줄 안내를 바꾼다 (None 이면 지움)
    pub fn notice(&mut self, lines: Option<Vec<String>>) {
        self.notice_lines = lines;
        self.notice_since = now_ms();
        self.dirty = true;
    }

    pub fn system(&mut self, message: &str, level: &str) {
        self.status = if level.trim() == "INFO" { message.to_owned() } else { format!("{}: {message}", level.trim()) };
        self.dirty = true;
    }

    fn home_timeline(&mut self, tab: HomeTab) -> &mut Timeline {
        match tab {
            HomeTab::ForYou => &mut self.for_you,
            HomeTab::Following => &mut self.following,
        }
    }

    fn profile_timeline(&mut self, screen_name: &str) -> &mut Timeline {
        self.profiles.entry(screen_name.to_lowercase()).or_default()
    }

    fn list_ref(&self) -> ListRef {
        match &self.view_profile {
            Some(name) => ListRef::Profile(name.clone()),
            None => ListRef::Home(self.tab.unwrap_or(HomeTab::ForYou)),
        }
    }

    fn list_mut(&mut self, list: &ListRef) -> &mut Timeline {
        match list {
            ListRef::Home(tab) => self.home_timeline(*tab),
            ListRef::Profile(name) => self.profile_timeline(name),
        }
    }

    fn timeline(&mut self) -> &mut Timeline {
        let list = self.list_ref();
        self.list_mut(&list)
    }

    // ── x.com 에 요청이 나가는 동작: 하나씩, 사람 속도로 ───────────────

    fn enqueue(&mut self, kind: String, job: Job) {
        if !self.connected || self.pending.contains(&kind) {
            return;
        }
        self.pending.insert(kind.clone());
        self.queue.push_back(Queued { kind, job });
        self.update_spinner();
        self.pump();
    }

    /// 앞의 요청이 끝났고 마지막 요청에서 1.5초가 지났으면 다음 요청을 보낸다
    fn pump(&mut self) {
        self.dispatch_at = None;
        if self.in_flight.is_some() {
            return;
        }
        while !self.queue.is_empty() {
            let now = Instant::now();
            if let Some(last) = self.last_action
                && now < last + MIN_ACTION_INTERVAL
            {
                self.dispatch_at = Some(last + MIN_ACTION_INTERVAL);
                return;
            }
            let Some(mut queued) = self.queue.pop_front() else { return };
            match self.begin(&mut queued.job) {
                Some(command) => {
                    self.last_action = Some(now);
                    if self.commands.send(command).is_err() {
                        self.pending.remove(&queued.kind);
                        self.system("feed worker stopped", "ERROR");
                        continue;
                    }
                    self.in_flight = Some(queued);
                    return;
                }
                // 할 일이 없어졌다 (탭이 이미 맞춰져 있는 등)
                None => {
                    self.pending.remove(&queued.kind);
                    self.update_spinner();
                }
            }
        }
    }

    /// 차례가 온 일을 Command 로. 그때의 상태를 읽는다
    fn begin(&mut self, job: &mut Job) -> Option<Command> {
        match job {
            Job::Profile { name } => {
                self.system(&format!("opening @{name}"), "INFO ");
                Some(Command::Profile(name.clone()))
            }
            Job::More { list, before, started } => {
                let list = list.clone();
                *before = self.list_mut(&list).tweets.len();
                *started = Some(Instant::now());
                self.system("fetching next page", "INFO ");
                Some(match list {
                    ListRef::Home(_) => Command::More,
                    ListRef::Profile(name) => Command::MoreProfile(name),
                })
            }
            Job::Refresh { profile } => {
                self.system("refreshing", "INFO ");
                Some(Command::Refresh { profile: profile.clone() })
            }
            Job::SyncTab { target } => {
                let tab = self.tab?;
                if Some(tab) == self.page_tab {
                    return None;
                }
                *target = Some(tab);
                Some(Command::SwitchTab(tab))
            }
            Job::Detail { id, screen_name, .. } => {
                Some(Command::Detail { id: id.clone(), screen_name: screen_name.clone() })
            }
        }
    }

    fn on_done(&mut self, result: Result<Outcome, String>) {
        let Some(Queued { kind, job }) = self.in_flight.take() else { return };
        self.pending.remove(&kind);
        let warn = |app: &mut App, e: &str| app.system(e.lines().next().unwrap_or(e), "WARN ");
        match (job, result) {
            (Job::Profile { name }, Ok(Outcome::Pages(0))) => {
                self.system(&format!("no tweets from @{name} (protected or not found?)"), "WARN ");
            }
            (Job::Profile { name }, Ok(_)) => {
                self.profile_loaded.insert(name.to_lowercase());
                self.system(&format!("@{name}"), "INFO ");
            }
            (Job::More { list, before, started }, Ok(outcome)) => {
                let took = started.map_or(0.0, |s| s.elapsed().as_secs_f64());
                let message = if outcome == Outcome::Pages(0) {
                    format!("no next page received in {took:.1}s")
                } else {
                    let added = self.list_mut(&list).tweets.len().saturating_sub(before);
                    format!("loaded {added} more tweets in {took:.1}s")
                };
                self.system(&message, "INFO ");
            }
            (Job::Refresh { .. }, Ok(_)) => self.system("refreshed", "INFO "),
            (Job::SyncTab { target }, result) => {
                match result {
                    Ok(_) => {
                        self.page_tab = target;
                        if let Some(t) = target
                            && self.tab == target
                        {
                            self.system(&format!("switched to {}", t.label()), "INFO ");
                        }
                    }
                    Err(e) => {
                        // 클릭이 실패하면 화면도 페이지에 맞춰 되돌린다
                        self.tab = self.page_tab;
                        warn(self, &e);
                    }
                }
                // 클릭하는 사이에 f 를 또 눌렀으면 한 번 더 맞춘다
                if self.tab != self.page_tab {
                    self.enqueue("tab".into(), Job::SyncTab { target: None });
                }
            }
            (Job::Detail { id, retweeted_by, .. }, result) => {
                let detail = self.details.get_mut(&id);
                match (detail, result) {
                    (Some(d), Ok(Outcome::Body(body))) => {
                        let c = parse_conversation(&body, &id);
                        if let Some(focal) = c.focal {
                            d.tweet = Tweet { retweeted_by, ..focal };
                        }
                        d.parents = c.parents;
                        d.replies = Replies::Loaded(c.replies);
                    }
                    (Some(d), Err(e)) => {
                        d.replies = Replies::Failed;
                        warn(self, &e);
                    }
                    _ => {}
                }
            }
            (_, Err(e)) => warn(self, &e),
        }
        self.update_spinner();
        self.dirty = true;
        self.pump();
    }

    /// 진행 중인 요청이 있으면 스피너를 돌리고, 없으면 멈춘다
    fn update_spinner(&mut self) {
        if !self.pending.is_empty() && self.spinner_next.is_none() {
            self.spinner_next = Some(Instant::now() + SPINNER_INTERVAL);
        } else if self.pending.is_empty() {
            self.spinner_next = None;
        }
    }

    /// 상태 표시줄 메시지 앞에 붙는 스피너
    fn busy_mark(&self) -> String {
        if self.pending.is_empty() { String::new() } else { format!("{} ", SPINNER[self.spinner_frame]) }
    }

    // ── 시간 ────────────────────────────────────────────────────────

    /// 다음에 깨어나야 할 시각 (요청 대기, 스피너, 보스 화면 로그, 자리 비움)
    pub fn next_deadline(&self) -> Option<Instant> {
        [self.dispatch_at, self.spinner_next, self.boss_next, self.idle_deadline].into_iter().flatten().min()
    }

    pub fn on_tick(&mut self, now: Instant) {
        if self.dispatch_at.is_some_and(|t| t <= now) {
            self.pump();
        }
        if let Some(t) = self.spinner_next
            && t <= now
        {
            self.spinner_frame = (self.spinner_frame + 1) % SPINNER.len();
            self.spinner_next = Some(now + SPINNER_INTERVAL);
            // 사진 화면은 다시 그리면 이미지를 또 보내므로 돌리지 않는다
            if !self.boss && self.mode != Mode::Photo {
                self.dirty = true;
            }
        }
        if self.boss_next.is_some_and(|t| t <= now) {
            self.boss_tick(now);
        }
        if self.idle_deadline.is_some_and(|t| t <= now) {
            self.idle_deadline = None;
            if !self.boss {
                self.toggle_boss();
            }
        }
    }

    /// 입력이 없으면 자동으로 보스 화면으로 바꾸는 타이머를 다시 맞춘다
    fn reset_idle(&mut self) {
        self.idle_deadline =
            (self.options.idle_seconds > 0).then(|| Instant::now() + Duration::from_secs(self.options.idle_seconds));
    }

    // ── 특정 사람의 글 ────────────────────────────────────────────────

    /// @아이디 또는 상세의 u: 그 사람의 글 목록을 연다. 한 번 받은 사람은 요청 없이 바로 보여준다
    fn open_profile(&mut self, raw: &str) {
        let name = raw.trim().trim_start_matches('@').to_owned();
        let valid = (1..=15).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return self.system(&format!("invalid id: {raw}"), "WARN ");
        }
        let key = name.to_lowercase();
        self.view_profile = Some(name.clone());
        self.mode = Mode::Feed;
        self.detail_stack.clear();
        self.loading_since = now_ms();
        self.profile_timeline(&name);
        if self.profile_loaded.contains(&key) {
            self.system(&format!("@{name}"), "INFO ");
        } else {
            self.enqueue(format!("profile:{key}"), Job::Profile { name });
        }
        self.dirty = true;
    }

    fn load_more(&mut self) {
        let list = self.list_ref();
        self.enqueue("more".into(), Job::More { list, before: 0, started: None });
    }

    fn refresh(&mut self) {
        let profile = self.view_profile.clone();
        self.enqueue("refresh".into(), Job::Refresh { profile });
    }

    /// f: 화면은 바로 바꾸고, 숨은 Chrome 의 탭 클릭은 뒤에서 한다
    fn switch_tab(&mut self) {
        let tab = self.tab.unwrap_or(HomeTab::ForYou).other();
        self.tab = Some(tab);
        self.loading_since = now_ms();
        self.system(&format!("switching to {}", tab.label()), "INFO ");
        self.enqueue("tab".into(), Job::SyncTab { target: None });
    }

    // ── 상세 ────────────────────────────────────────────────────────

    /// 목록에서 연다: 스택을 비우고 새로 시작
    fn open_detail(&mut self, t: Tweet) {
        self.detail_stack.clear();
        self.show_detail(t);
    }

    fn current_detail(&self) -> Option<&Detail> {
        self.details.get(self.detail.as_ref()?)
    }

    fn detail_view(&self) -> Option<DetailView> {
        let d = self.current_detail()?;
        Some(detail_view(&d.tweet, self.cols as usize, &d.replies, &d.parents, self.thumb_rows()))
    }

    fn thumb_rows(&self) -> usize {
        if self.thumbs && self.image != ImageProtocol::None { THUMB_ROWS } else { 0 }
    }

    /// 상세 화면에서 고른 답글·상위 트윗으로 들어간다: 지금 화면을 스택에 쌓는다
    fn enter_selected(&mut self) {
        let Some(id) = self.detail.clone() else { return };
        let picked = self.detail_view().and_then(|v| Some(v.blocks.get(self.detail_selected?)?.tweet.clone()));
        let Some(tweet) = picked else { return self.system("select a reply with ] / [ first", "INFO ") };
        let frame = DetailFrame { id, scroll: self.detail_scroll, selected: self.detail_selected, thumbs: self.thumbs };
        self.detail_stack.push(frame);
        self.show_detail(tweet);
    }

    /// 한 단계 뒤로: 스택이 비어 있으면 목록으로
    fn detail_back(&mut self) {
        match self.detail_stack.pop() {
            None => self.mode = Mode::Feed,
            Some(frame) => {
                self.detail = Some(frame.id);
                self.detail_scroll = frame.scroll;
                self.detail_selected = frame.selected;
                self.thumbs = frame.thumbs;
            }
        }
    }

    /// ] / [ : 답글·상위 트윗을 하나씩 고르고, 화면 밖이면 그 헤더가 위쪽에 오도록 스크롤
    fn select_block(&mut self, dir: i64) {
        let Some(view) = self.detail_view() else { return };
        if view.blocks.is_empty() {
            return self.system("no replies to select", "INFO ");
        }
        let last = view.blocks.len() as i64 - 1;
        let next = match self.detail_selected {
            None => {
                if dir == 1 {
                    0
                } else {
                    last
                }
            }
            Some(cur) => (cur as i64 + dir).clamp(0, last),
        } as usize;
        self.detail_selected = Some(next);
        let line = view.blocks[next].line as i64;
        if line < self.detail_scroll || line >= self.detail_scroll + self.list_height() as i64 - 2 {
            self.detail_scroll = (line - 1).max(0);
        }
    }

    fn show_detail(&mut self, t: Tweet) {
        self.mode = Mode::Detail;
        self.detail_scroll = 0;
        self.detail_selected = None;
        self.thumbs = false;
        let stale = self.details.get(&t.id).is_none_or(|d| d.replies == Replies::Failed);
        if stale {
            self.details.insert(t.id.clone(), Detail { tweet: t.clone(), parents: vec![], replies: Replies::Loading });
            let job = Job::Detail {
                id: t.id.clone(),
                screen_name: t.author.screen_name.clone(),
                retweeted_by: t.retweeted_by.clone(),
            };
            self.enqueue(format!("detail:{}", t.id), job);
        }
        self.detail = Some(t.id);
        self.dirty = true;
    }

    fn all_media(&self) -> Vec<Media> {
        self.current_detail().map_or_else(Vec::new, |d| {
            d.tweet.media.iter().chain(d.tweet.quoted.iter().flat_map(|q| &q.media)).cloned().collect()
        })
    }

    /// p: 첨부 아래에 미리보기를 펼치거나 접는다. 펼칠 때 첨부가 화면 밖이면 그 위치로 스크롤한다
    fn toggle_thumbs(&mut self) {
        if self.all_media().is_empty() {
            return self.system("no attachments", "INFO ");
        }
        if self.image == ImageProtocol::None {
            return self.system("this terminal can't draw images — o: open in browser", "INFO ");
        }
        self.thumbs = !self.thumbs;
        if self.thumbs
            && let Some(view) = self.detail_view()
            && let Some(first) = view.lines.iter().position(|l| parse_thumb_mark(l).is_some())
        {
            // 첨부 줄(미리보기 바로 위)부터 미리보기 끝까지 보이게
            let (first, height) = (first as i64, self.list_height() as i64);
            if first - 1 < self.detail_scroll || first + THUMB_ROWS as i64 > self.detail_scroll + height {
                self.detail_scroll = (first - 2).max(0);
            }
        }
        self.dirty = true;
    }

    fn open_photos(&mut self) {
        let media = self.all_media();
        if media.is_empty() {
            return self.system("no attachments", "INFO ");
        }
        self.photos = media;
        self.photo_index = 0;
        self.mode = Mode::Photo;
        self.dirty = true;
    }

    fn open(&mut self, url: &str) {
        if !(self.open_url)(url) {
            self.system(&format!("cannot open {url}"), "WARN ");
        }
    }

    // ── 키 ───────────────────────────────────────────────────────────

    pub fn on_key(&mut self, key: &str) {
        // 키·마우스 입력은 모두 활동으로 본다
        self.reset_idle();
        self.dirty = true;
        if key == "ctrl-c" {
            self.quit = true;
            return;
        }
        // 보스 키는 어느 화면에서든 같은 키로 동작해야 한다. 다만 입력줄(/ @)에서는 b 가 글자이므로 Esc 만
        if key == "esc" || (key == "b" && (self.input.is_none() || self.boss)) {
            return self.toggle_boss();
        }
        // 가짜 화면에서는 다른 키를 모두 무시한다 (옆에서 보는 사람 앞에서 실수로 트윗이 나오지 않게)
        if self.boss {
            return;
        }
        if let Some((x, y)) = parse_click(key) {
            return self.on_click(x, y);
        }
        match key {
            "mouseback" => return self.on_mouse_back(),
            "mouse" => return,
            _ => {}
        }
        if self.input.is_some() {
            return self.on_input_key(key);
        }
        if self.mode == Mode::Welcome {
            return self.on_welcome_key(key);
        }
        if key == "?" && self.mode != Mode::Help {
            return self.open_help();
        }
        match self.mode {
            Mode::Feed => self.on_feed_key(key),
            Mode::Detail => self.on_detail_key(key),
            Mode::Help => self.on_help_key(key),
            Mode::Photo => self.on_photo_key(key),
            Mode::Welcome => {}
        }
    }

    /// 왼쪽 클릭. 안 고른 트윗을 누르면 고르고, 고른 트윗을 다시 누르면 연다 (그래서 더블클릭 = 고르고 열기).
    /// 상태 표시줄의 `q:back`·`?:help` 같은 안내를 누르면 그 키를 누른 것과 같다. x, y 는 1부터
    fn on_click(&mut self, x: u16, y: u16) {
        // 입력줄(/ @)을 쓰는 중에는 무시한다
        if self.input.is_some() {
            return;
        }
        let col = x.saturating_sub(1) as usize;
        if y == self.rows {
            if col < self.back_width {
                return self.on_key("q");
            }
            if let Some(key) = col.checked_sub(self.hints.0).and_then(|c| hint_key_at(&self.hints.1, c)) {
                self.on_key(&key);
            }
            return;
        }
        let row = y.saturating_sub(1) as usize;
        match self.mode {
            Mode::Feed => {
                let Some(&index) = self.row_tweet.get(row) else { return };
                let tl = self.timeline();
                let Some(t) = tl.tweets.get(index).cloned() else { return };
                if index == tl.selected {
                    return self.open_detail(t);
                }
                tl.selected = index;
            }
            Mode::Detail => {
                let line = self.detail_scroll as usize + row;
                let Some(view) = self.detail_view() else { return };
                let Some(index) = view.blocks.iter().position(|b| line >= b.line && line < b.end) else { return };
                if Some(index) == self.detail_selected {
                    return self.enter_selected();
                }
                self.detail_selected = Some(index);
            }
            _ => {}
        }
    }

    /// 마우스 옆 뒤로 버튼: q 와 같은 "뒤로". 다만 홈 목록에서는 q 가 종료라서 아무것도 하지 않는다
    /// (실수로 눌러 꺼지지 않게). 첫 실행 안내에서도 q 가 종료라 무시한다
    fn on_mouse_back(&mut self) {
        if self.input.is_some() || self.mode == Mode::Welcome {
            return;
        }
        if self.mode == Mode::Feed && self.view_profile.is_none() {
            return;
        }
        self.on_key("q");
    }

    fn on_feed_key(&mut self, key: &str) {
        let tl = self.timeline();
        let (at_end, len, current) = (tl.at_end(), tl.tweets.len() as i64, tl.current().cloned());
        match key {
            "j" | "down" | "wheeldown" | "ctrl-d" | "pagedown" | "space" if at_end => self.load_more(),
            "j" | "down" | "wheeldown" => tl.move_by(1),
            "ctrl-d" | "pagedown" | "space" => tl.move_by(HALF_PAGE_TWEETS),
            "k" | "up" | "wheelup" => tl.move_by(-1),
            "ctrl-u" | "pageup" => tl.move_by(-HALF_PAGE_TWEETS),
            "g" | "home" => tl.move_by(-len),
            "G" | "end" => tl.move_by(len),
            "enter" | "l" | "right" => {
                if let Some(t) = current {
                    self.open_detail(t);
                }
            }
            "o" => {
                if let Some(t) = current {
                    self.open(&t.url());
                }
            }
            "m" => self.load_more(),
            "r" => self.refresh(),
            "f" => {
                if self.view_profile.is_some() {
                    return self.system("q: back to home timeline first", "INFO ");
                }
                self.switch_tab();
            }
            "/" | "@" => self.input = Some(Input { kind: key.chars().next().unwrap_or('/'), text: String::new() }),
            "n" => self.search_next(1, false),
            "N" => self.search_next(-1, false),
            "q" => {
                // 사람의 글을 보고 있으면 홈 목록으로, 아니면 종료
                if self.view_profile.take().is_some() {
                    self.system("home timeline", "INFO ");
                } else {
                    self.quit = true;
                }
            }
            _ => self.dirty = false,
        }
    }

    /// 상태 표시줄 입력줄: / 는 검색, @ 는 그 사람의 글 열기
    fn on_input_key(&mut self, key: &str) {
        let Some(input) = self.input.as_mut() else { return };
        match key {
            "enter" => {
                let Input { kind, text } = self.input.take().expect("input");
                if kind == '@' {
                    if !text.trim().is_empty() {
                        self.open_profile(&text);
                    }
                    return;
                }
                self.query = clean_text(&text);
                if self.query.is_empty() {
                    self.system("search cleared", "INFO ");
                } else {
                    self.search_next(1, true);
                }
            }
            // 빈 상태에서 지우면 취소
            "backspace" => {
                if input.text.pop().is_none() {
                    self.input = None;
                }
            }
            "ctrl-g" | "ctrl-u" => self.input = None,
            "space" => input.text.push(' '),
            // 글자 하나(한글 등 조합이 끝난 글자 포함)만 받는다. 방향키 등 이름 있는 키는 무시
            _ => {
                let mut chars = key.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if c >= ' ' => input.text.push(c),
                    _ => self.dirty = false,
                }
            }
        }
    }

    /// dir 방향으로 다음 일치로 이동. first: 새 검색이라 지금 트윗부터 본다
    fn search_next(&mut self, dir: i64, first: bool) {
        if self.query.is_empty() {
            return self.system("no previous search (/ to search)", "INFO ");
        }
        let query = self.query.clone();
        let tl = self.timeline();
        let Some(hit) = find_match(&tl.tweets, &query, tl.selected, dir, first) else {
            return self.system(&format!("pattern not found: {query}"), "INFO ");
        };
        tl.selected = hit.index;
        let (nth, total) = match_position(&tl.tweets, &query, hit.index);
        let wrapped = match (hit.wrapped, dir) {
            (false, _) => "",
            (true, 1) => " (wrapped to top)",
            (true, _) => " (wrapped to bottom)",
        };
        self.system(&format!("/{query} {nth}/{total}{wrapped}"), "INFO ");
    }

    /// 스크롤 키 (상세·도움말·안내가 함께 쓴다). 스크롤 키가 아니면 false
    fn scroll_key(key: &str, scroll: &mut i64, page: i64) -> bool {
        match key {
            "j" | "down" => *scroll += 1,
            "k" | "up" => *scroll -= 1,
            "wheeldown" => *scroll += WHEEL_LINES,
            "wheelup" => *scroll -= WHEEL_LINES,
            "ctrl-d" | "pagedown" | "space" => *scroll += page,
            "ctrl-u" | "pageup" => *scroll -= page,
            "g" | "home" => *scroll = 0,
            "G" | "end" => *scroll = i64::MAX / 2,
            _ => return false,
        }
        true
    }

    fn half_page(&self) -> i64 {
        1.max(self.list_height() as i64 / 2)
    }

    fn on_detail_key(&mut self, key: &str) {
        let page = self.half_page();
        if Self::scroll_key(key, &mut self.detail_scroll, page) {
            return;
        }
        match key {
            "p" => self.toggle_thumbs(),
            "P" => self.open_photos(),
            "]" | "tab" => self.select_block(1),
            "[" | "shift-tab" => self.select_block(-1),
            "enter" | "l" | "right" => self.enter_selected(),
            "u" => {
                if let Some(name) = self.current_detail().map(|d| d.tweet.author.screen_name.clone()) {
                    self.open_profile(&name);
                }
            }
            "o" => {
                // 답글을 골라 두었으면 그 트윗을, 아니면 지금 트윗을 연다
                let picked = self.detail_view().and_then(|v| Some(v.blocks.get(self.detail_selected?)?.tweet.url()));
                if let Some(url) = picked.or_else(|| self.current_detail().map(|d| d.tweet.url())) {
                    self.open(&url);
                }
            }
            "q" | "h" | "left" | "backspace" => self.detail_back(),
            _ => self.dirty = false,
        }
    }

    // ── 도움말 ───────────────────────────────────────────────────────

    /// 지금 화면의 키 설명이 위에 오도록 연다
    fn open_help(&mut self) {
        if matches!(self.mode, Mode::Help | Mode::Welcome) {
            return;
        }
        self.help_return = self.mode;
        let section = match self.mode {
            Mode::Feed if self.view_profile.is_some() => HelpSection::Profile,
            Mode::Feed => HelpSection::Feed,
            Mode::Detail => HelpSection::Detail,
            _ => HelpSection::Photo,
        };
        let at = help_view(self.cols as usize).sections.get(&section).copied().unwrap_or(0) as i64;
        self.help_scroll = if section == HelpSection::Feed { 0 } else { (at - 1).max(0) };
        self.mode = Mode::Help;
    }

    fn on_help_key(&mut self, key: &str) {
        let page = self.half_page();
        if Self::scroll_key(key, &mut self.help_scroll, page) {
            return;
        }
        match key {
            "q" | "?" | "h" | "backspace" => self.mode = self.help_return,
            _ => self.dirty = false,
        }
    }

    fn on_welcome_key(&mut self, key: &str) {
        let page = self.half_page();
        if Self::scroll_key(key, &mut self.welcome_scroll, page) {
            return;
        }
        match key {
            "enter" => {
                mark_welcome_seen(&self.options.data_dir);
                self.mode = Mode::Feed;
                self.ready = true;
            }
            // 확인하지 않고 끝내면 다음에 다시 보여준다
            "q" => self.quit = true,
            _ => {}
        }
    }

    fn on_photo_key(&mut self, key: &str) {
        let n = self.photos.len().max(1);
        match key {
            "l" | "j" | "right" | "down" | "space" => self.photo_index = (self.photo_index + 1) % n,
            "h" | "k" | "left" | "up" => self.photo_index = (self.photo_index + n - 1) % n,
            "o" => {
                if let Some(link) = self.photos.get(self.photo_index).map(|m| m.link.clone()) {
                    self.open(&link);
                }
            }
            "q" | "backspace" | "P" => self.mode = Mode::Detail,
            _ => self.dirty = false,
        }
    }

    fn toggle_boss(&mut self) {
        self.boss = !self.boss;
        self.boss_next = None;
        if self.boss {
            // 화면이 비어 보이지 않게 바로 채운다. 시각은 지난 몇십 초에 흩어 놓아 계속 돌던 로그처럼 보이게
            // 지금 시각에서 거슬러 올라가며 찍고 뒤집는다 (시각이 겹치지 않게)
            let mut at = now_ms();
            self.boss_lines.clear();
            for _ in 0..self.rows {
                self.boss_lines.push(fake_log_line(&mut self.rng, at));
                at -= self.rng.int(50, 900);
            }
            self.boss_lines.reverse();
            self.schedule_boss(Instant::now());
        }
        self.dirty = true;
    }

    /// 실제 로그처럼 간격이 들쭉날쭉하게
    fn schedule_boss(&mut self, now: Instant) {
        self.boss_next = Some(now + Duration::from_millis(self.rng.int(120, 900) as u64));
    }

    /// 가끔은 몇 줄씩 몰아서
    fn boss_tick(&mut self, now: Instant) {
        let burst = if self.rng.float() < 0.15 { self.rng.int(3, 8) } else { 1 };
        for _ in 0..burst {
            let line = fake_log_line(&mut self.rng, now_ms());
            self.boss_lines.push(line);
        }
        let keep = self.rows as usize;
        if self.boss_lines.len() > keep {
            self.boss_lines.drain(..self.boss_lines.len() - keep);
        }
        self.schedule_boss(now);
        self.dirty = true;
    }

    // ── 그리기 ───────────────────────────────────────────────────────

    /// 마지막 줄은 상태 표시줄
    fn list_height(&self) -> usize {
        (self.rows as usize).saturating_sub(1).max(1)
    }

    pub fn view(&mut self) -> Screen {
        if self.boss {
            let width = self.cols as usize;
            let skip = self.boss_lines.len().saturating_sub(self.rows as usize);
            let lines = self.boss_lines[skip..].iter().map(|l| Line::raw(truncate_width(l, width))).collect();
            return Screen { lines, status: None, images: vec![] };
        }
        match self.mode {
            Mode::Photo => self.view_photo(),
            Mode::Detail => self.view_detail(),
            Mode::Help => self.view_help(),
            Mode::Welcome => self.view_welcome(),
            Mode::Feed => self.view_feed(),
        }
    }

    /// 뒤로 갈 곳이 있는 화면인지 (홈 목록·첫 실행 안내는 q 가 종료라 없음)
    fn can_go_back(&self) -> bool {
        match self.mode {
            Mode::Welcome => false,
            Mode::Feed => self.view_profile.is_some(),
            _ => true,
        }
    }

    fn status_line(&mut self, left: &str, right: &str) -> Line<'static> {
        let width = self.cols as usize;
        let r = if (display_width(right) + 1) * 2 < width { right } else { "" };
        let back = if self.can_go_back() { BACK_HINT } else { "" };
        self.back_width = display_width(back);
        let left = if back.is_empty() { left.to_owned() } else { format!("{back}{}", left.trim_start()) };
        let l = pad_width(&left, width.saturating_sub(display_width(r)));
        // 안내를 클릭할 수 있게 위치를 기억한다
        self.hints = (display_width(&l), r.to_owned());
        Line::from(dim(format!("{l}{r}")))
    }

    fn tweet_lines(&self, t: &Tweet, selected: bool) -> Vec<Line<'static>> {
        let width = self.cols as usize;
        let b = tweet_block(t, width, "feed-worker");
        let plain = b.header();
        let header = if selected {
            Line::from(reverse(pad_width(&plain, width)))
        } else if display_width(&plain) > width {
            Line::from(dim(truncate_width(&plain, width)))
        } else {
            let mut spans = vec![dim(b.prefix.clone()), Span::raw(" "), bold(b.who.clone())];
            if !b.meta.is_empty() {
                spans.extend([Span::raw(" "), dim(b.meta.clone())]);
            }
            Line::from(spans)
        };
        let dimmed = Style::new().add_modifier(Modifier::DIM);
        let mut lines = vec![header];
        lines.extend(b.body.iter().map(|l| marked(&truncate_width(l, width), &self.query, Style::new())));
        lines.extend(b.quote.iter().map(|l| marked(&truncate_width(l, width), &self.query, dimmed)));
        lines
    }

    fn tweet_height(&self, t: &Tweet) -> usize {
        let b = tweet_block(t, self.cols as usize, "feed-worker");
        1 + b.body.len() + b.quote.len()
    }

    fn view_feed(&mut self) -> Screen {
        let height = self.list_height();
        let list = self.list_ref();
        // 선택한 트윗이 화면 안에 들어오도록 맨 위 위치를 조정
        let mut tl = std::mem::take(self.list_mut(&list));
        if tl.selected < tl.top {
            tl.top = tl.selected;
        }
        while tl.top < tl.selected {
            let used: usize = (tl.top..=tl.selected).map(|i| self.tweet_height(&tl.tweets[i])).sum();
            if used <= height {
                break;
            }
            tl.top += 1;
        }
        let mut lines = Vec::new();
        self.row_tweet.clear();
        let mut i = tl.top;
        while i < tl.tweets.len() && lines.len() < height {
            let block = self.tweet_lines(&tl.tweets[i], i == tl.selected);
            self.row_tweet.extend(std::iter::repeat_n(i, block.len()));
            lines.extend(block);
            i += 1;
        }
        let empty = tl.tweets.is_empty();
        let pos = if empty { "0/0".to_owned() } else { format!("{}/{}", tl.selected + 1, tl.tweets.len()) };
        *self.list_mut(&list) = tl;

        if empty {
            if let Some(notice) = &self.notice_lines {
                for l in notice {
                    let line = format!("{} INFO  [bootstrap] {l}", format_timestamp(self.notice_since));
                    lines.extend(wrap_log(&line, self.cols as usize).into_iter().map(Line::raw));
                }
            } else {
                let what = match (&self.view_profile, self.tab) {
                    (Some(name), _) => format!("loading @{name}…"),
                    (None, Some(tab)) => format!("loading {}…", tab.label()),
                    (None, None) => "waiting for timeline…".into(),
                };
                lines.push(Line::from(dim(format!(
                    "{} INFO  [bootstrap] {what}",
                    format_timestamp(self.loading_since)
                ))));
            }
        }
        lines.truncate(height);

        let tab = match (&self.view_profile, self.tab) {
            (Some(name), _) => format!("@{name}"),
            (None, Some(tab)) => tab.label().into(),
            (None, None) => "…".into(),
        };
        // 검색어 입력 중에는 상태 표시줄이 입력줄이 된다 (less 처럼)
        let status = match &self.input {
            Some(input) => Line::from(vec![
                Span::raw(format!("{}{}", input.kind, input.text)),
                reverse(" "),
                dim(format!(
                    "  enter: {}  backspace on empty: cancel",
                    if input.kind == '@' { "open" } else { "search" }
                )),
            ]),
            None => {
                let left = format!(" feed-worker.log [{tab}] {pos} — {}{}", self.busy_mark(), self.status);
                let right =
                    if self.view_profile.is_some() { "j/k enter q:home ?:help " } else { "j/k enter f:tab ?:help " };
                self.status_line(&left, right)
            }
        };
        Screen { lines, status: Some(status), images: vec![] }
    }

    fn view_detail(&mut self) -> Screen {
        let Some(view) = self.detail_view() else { return Screen { lines: vec![], status: None, images: vec![] } };
        let Some(d) = self.current_detail() else { return Screen { lines: vec![], status: None, images: vec![] } };
        let (id, has_media) = (
            d.tweet.id.clone(),
            !d.tweet.media.is_empty() || d.tweet.quoted.as_ref().is_some_and(|q| !q.media.is_empty()),
        );
        let width = self.cols as usize;
        let height = self.list_height();
        let all = &view.lines;
        let selected_line = self.detail_selected.and_then(|i| view.blocks.get(i)).map(|b| b.line);
        self.detail_scroll = self.detail_scroll.clamp(0, (all.len() as i64 - height as i64).max(0));
        let scroll = self.detail_scroll as usize;
        let media = self.all_media();
        let mut images = vec![];
        let lines = all
            .iter()
            .enumerate()
            .skip(scroll)
            .take(height)
            .map(|(n, l)| {
                // 썸네일 자리: 화면 안에 통째로 들어오는 것만 그린다 (iterm 방식은 이미지를 잘라 그릴 수 없다)
                if let Some((index, row)) = parse_thumb_mark(l) {
                    let i = n - scroll;
                    if i >= row && i - row + THUMB_ROWS <= height {
                        if row == 0
                            && let Some(m) = media.get(index)
                        {
                            let (cols, rows) = fit_cells(m.width, m.height, THUMB_MAX_COLS, THUMB_ROWS as u16);
                            let url = image_url(m, self.image, "240x240");
                            images.push(ImageSpot {
                                url,
                                row: i as u16,
                                col: THUMB_INDENT,
                                cols,
                                rows,
                                report_errors: false,
                            });
                        }
                        return Line::raw("");
                    }
                    // 걸쳐 있으면 처음 보이는 줄에만 안내
                    return if i == 0 || row == 0 {
                        Line::from(dim(format!("{}[preview — scroll to show]", " ".repeat(THUMB_INDENT as usize))))
                    } else {
                        Line::raw("")
                    };
                }
                if Some(n) == selected_line {
                    return Line::from(reverse(pad_width(l, width)));
                }
                let t = truncate_width(l, width);
                // key/value 의 key 는 흐리게
                match split_key(&t) {
                    Some((key, value)) => Line::from(vec![dim(key.to_owned()), Span::raw(value.to_owned())]),
                    None => Line::raw(t),
                }
            })
            .collect();
        let end = all.len().min(scroll + height);
        let photos = match (has_media, self.thumbs) {
            (false, _) => "",
            (true, false) => "p:show photos ",
            (true, true) => "p:hide photos ",
        };
        let hints = format!("j/k ]/[ {photos}q:back ?:help ");
        let depth = if self.detail_stack.is_empty() {
            String::new()
        } else {
            format!(" depth={}", self.detail_stack.len() + 1)
        };
        let left = format!(" event {id}{depth} {end}/{} — {}{}", all.len(), self.busy_mark(), self.status);
        let status = self.status_line(&left, &hints);
        Screen { lines, status: Some(status), images }
    }

    fn view_scrolled(
        &mut self,
        all: Vec<String>,
        scroll: i64,
        bold_line: impl Fn(usize, &str) -> bool,
    ) -> (Vec<Line<'static>>, i64, usize) {
        let width = self.cols as usize;
        let height = self.list_height();
        let scroll = scroll.clamp(0, (all.len() as i64 - height as i64).max(0));
        let lines = all
            .iter()
            .enumerate()
            .skip(scroll as usize)
            .take(height)
            .map(|(n, l)| {
                let t = truncate_width(l, width);
                if bold_line(n, &t) { Line::from(bold(t)) } else { Line::raw(t) }
            })
            .collect();
        let end = all.len().min(scroll as usize + height);
        (lines, scroll, end)
    }

    fn view_help(&mut self) -> Screen {
        let help = help_view(self.cols as usize);
        let total = help.lines.len();
        let titles: HashSet<usize> = help.sections.values().copied().collect();
        // man 페이지처럼 섹션 제목(NAME, KEYS, LIST …)은 굵게
        let (lines, scroll, end) = self.view_scrolled(help.lines, self.help_scroll, |n, t| {
            titles.contains(&n) || t.starts_with(|c: char| c.is_ascii_uppercase())
        });
        self.help_scroll = scroll;
        let status = self.status_line(&format!(" Manual page feed-worker(1) line {end}/{total}"), "j/k q:close ");
        Screen { lines, status: Some(status), images: vec![] }
    }

    fn view_welcome(&mut self) -> Screen {
        let all = welcome_view(self.cols as usize);
        let total = all.len();
        let (lines, scroll, end) =
            self.view_scrolled(all, self.welcome_scroll, |_, t| t.starts_with(|c: char| c.is_ascii_uppercase()));
        self.welcome_scroll = scroll;
        let status =
            self.status_line(&format!(" Manual page feed-worker(7) line {end}/{total}"), "enter:continue q:quit ");
        Screen { lines, status: Some(status), images: vec![] }
    }

    fn view_photo(&mut self) -> Screen {
        let Some(m) = self.photos.get(self.photo_index).cloned() else {
            return Screen { lines: vec![], status: None, images: vec![] };
        };
        let kind = match m.kind {
            MediaType::Photo => "photo",
            MediaType::Video => "video",
            MediaType::AnimatedGif => "animated_gif",
        };
        let extra = if m.kind == MediaType::Photo { "" } else { " (thumbnail, o: play in browser)" };
        let label = format!("{kind} {}/{}{extra}", self.photo_index + 1, self.photos.len());
        let status = self.status_line(&format!(" attachment {label}"), "h/l q:back ?:help ");
        if self.image == ImageProtocol::None {
            let lines = [
                "this terminal can't draw images (TL_IMAGE=iterm|kitty to force)",
                "",
                &m.link,
                "",
                "press o to open in the browser",
            ]
            .into_iter()
            .map(|l| Line::raw(l.to_owned()))
            .collect();
            return Screen { lines, status: Some(status), images: vec![] };
        }
        let (cols, rows) = fit_cells(m.width, m.height, self.cols, self.list_height() as u16);
        let url = image_url(&m, self.image, "medium");
        let spot = ImageSpot { url, row: 0, col: 0, cols, rows, report_errors: true };
        Screen { lines: vec![Line::from(dim("loading image…"))], status: Some(status), images: vec![spot] }
    }
}

/// 상세 화면의 `key  value` 줄 (들여 쓰지 않은 줄의 `[a-z_.]+:?` 뒤에 공백). key 와 공백, 나머지
fn split_key(line: &str) -> Option<(&str, &str)> {
    let name_end = line.find(|c: char| !(c.is_ascii_lowercase() || c == '_' || c == '.')).unwrap_or(line.len());
    if name_end == 0 {
        return None;
    }
    let after_colon = if line[name_end..].starts_with(':') { name_end + 1 } else { name_end };
    let spaces = line[after_colon..].len() - line[after_colon..].trim_start_matches(' ').len();
    if spaces == 0 {
        return None;
    }
    Some(line.split_at(after_colon + spaces))
}

#[cfg(test)]
mod tests;
