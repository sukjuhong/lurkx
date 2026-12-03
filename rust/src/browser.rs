//! 기본 모드: 최소화된 Chrome 창이 x.com 을 열고, 페이지가 받은 응답을 그대로 읽는다.
//! 요청을 만들거나 바꾸지 않는다 — 페이지가 평소처럼 요청하고, 우리는 응답만 관찰한다.
//! 페이지를 움직이는 것도 사람과 같은 입력(휠, 클릭, 페이지 이동)으로만 한다.
//!
//! headless 를 쓰지 않는 이유: x.com 은 HeadlessChrome 을 첫 페이지부터 차단한다.
//! UA 위조로 우회하지 않고, 일반 Chrome 을 띄운 뒤 창만 최소화한다.
//!
//! TS 버전은 Playwright 를 썼다. 같은 모습이 되도록 Playwright 가 Chrome 에 넘기던 인자와 페이지 설정을 그대로 쓴다.
//! 다만 --no-sandbox 는 넣지 않는다: 로그인한 계정으로 x.com 을 여는 브라우저라 샌드박스를 끌 이유가 없다.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::cdp::{Cdp, CdpEvent, Pipes};
use crate::paths::data_dir;
use crate::watcher::{Backend, Command, Event, HomeTab, Outcome};

pub const X_ORIGIN: &str = "https://x.com";
const VIEWPORT: (f64, f64) = (1280.0, 900.0);
/// m 한 번: 휠을 조금씩 굴리다가 다음 페이지 응답이 오면 멈춘다. 사람이 몇 번 굴리는 정도의 양
const WHEEL_STEP_PX: f64 = 2500.0;
const WHEEL_STEP_INTERVAL: Duration = Duration::from_millis(200);
const MAX_WHEEL_STEPS: usize = 8;
const RESPONSE_WAIT: Duration = Duration::from_secs(3);
const DETAIL_TIMEOUT: Duration = Duration::from_secs(15);
const PROFILE_TIMEOUT: Duration = Duration::from_secs(15);
const NAVIGATION_TIMEOUT: Duration = Duration::from_secs(30);
const CLICK_TIMEOUT: Duration = Duration::from_secs(5);
/// 로그인 안 된 경우 클라이언트에서 리다이렉트되는 시간
const LOGIN_REDIRECT_WAIT: Duration = Duration::from_secs(4);
const TAB_SELECTOR: &str = r#"[data-testid="primaryColumn"] [role="tablist"] [role="tab"]"#;
const HOME_OPERATIONS: [&str; 2] = ["HomeTimeline", "HomeLatestTimeline"];
/// 프로필의 글 목록 응답 (게시물 탭). 답글 탭은 UserTweetsAndReplies
const PROFILE_OPERATIONS: [&str; 2] = ["UserTweets", "UserTweetsAndReplies"];

/// Playwright 1.65 가 Chrome 에 넘기는 인자 (chromiumSwitches). --use-mock-keychain 은 뺀다:
/// login() 에서 일반 Chrome 이 실제 키체인으로 암호화해 저장한 쿠키를 읽기 위해 (TS 버전과 같음)
const CHROME_SWITCHES: &[&str] = &[
    "--disable-field-trial-config",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-back-forward-cache",
    "--disable-breakpad",
    "--disable-component-extensions-with-background-pages",
    "--disable-component-update",
    "--no-default-browser-check",
    "--disable-default-apps",
    "--disable-dev-shm-usage",
    "--disable-edgeupdater",
    "--disable-extensions",
    "--disable-features=AvoidUnnecessaryBeforeUnloadCheckSync,DestroyProfileOnBrowserClose,HttpsUpgrades,\
HttpsFirstBalancedModeAutoEnable,LensOverlay,MediaRouter,PaintHolding,ThirdPartyStoragePartitioning,\
AvoidCorsURLLoaderRestartOnRedirect,TcpPortRandomizationWin,OptimizationHints,NetworkTimeServiceQuerying,\
AimEnabled,PreconnectToSearch,msForceBrowserSignIn,msEdgeUpdateLaunchServicesPreferredVersion",
    "--enable-features=CDPScreenshotNewSurface,SkipListAccountsWithoutGaiaCookies",
    "--allow-pre-commit-input",
    "--disable-hang-monitor",
    "--disable-ipc-flooding-protection",
    "--disable-popup-blocking",
    "--disable-prompt-on-repost",
    "--disable-renderer-backgrounding",
    "--disable-updater-scheduler",
    "--force-color-profile=srgb",
    "--metrics-recording-only",
    "--no-first-run",
    "--password-store=basic",
    "--no-service-autorun",
    "--disable-search-engine-choice-screen",
    "--unsafely-disable-devtools-self-xss-warnings",
    "--enable-unsafe-swiftshader",
    "--edge-skip-compat-layer-relaunch",
    "--disable-stack-profiler",
    "--disable-infobars",
    "--disable-sync",
    "--do-not-de-elevate",
];

/// 브라우저를 띄우는 데 필요한 것
#[derive(Clone)]
pub struct BrowserConfig {
    pub chrome: PathBuf,
    /// 로그인 세션(쿠키)이 저장되는 전용 프로필. 평소 쓰는 Chrome 프로필과 분리되어 있다
    pub profile_dir: PathBuf,
    /// 창을 최소화하지 않는다 (디버깅)
    pub show: bool,
    /// https://x.com (확인용 로컬 서버를 쓸 때만 바꾼다)
    pub origin: String,
}

impl BrowserConfig {
    pub fn from_env(show: bool) -> Self {
        let profile_dir =
            std::env::var_os("TL_PROFILE_DIR").map_or_else(|| data_dir().join("chrome-profile"), PathBuf::from);
        let chrome = std::env::var_os("TL_CHROME_PATH").map_or_else(
            || PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
            PathBuf::from,
        );
        BrowserConfig { chrome, profile_dir, show, origin: X_ORIGIN.into() }
    }

    fn is_login_url(&self, url: &str) -> bool {
        let login = ["/login", "/i/flow/login"].iter().any(|p| {
            url.match_indices(p).any(|(i, m)| {
                // \b: 뒤가 글자·숫자·_ 가 아니어야 한다
                !url[i + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            })
        });
        login || url == format!("{}/", self.origin)
    }
}

/// x.com GraphQL 요청 URL 의 오퍼레이션 이름 (HomeTimeline, TweetDetail 등)
pub fn operation_name(url: &str) -> Option<&str> {
    let rest = &url[url.find("/i/api/graphql/")? + "/i/api/graphql/".len()..];
    let rest = &rest[rest.find('/')? + 1..];
    let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Home,
    Detail,
    Profile,
}

/// 페이지 쪽 이벤트를 처리하는 태스크와 명령을 처리하는 쪽이 함께 보는 상태
#[derive(Default)]
struct Shared {
    /// 받은 홈 타임라인 응답 수
    pages: AtomicUsize,
    /// 받은 프로필 글 목록 응답 수와 지금 열려 있는 아이디
    profile_pages: AtomicUsize,
    profile_name: Mutex<String>,
    /// 상세를 기다리는 쪽
    detail_waiter: Mutex<Option<oneshot::Sender<Value>>>,
    /// 페이지 이동(DOMContentLoaded)을 기다리는 쪽 (세션별)
    dom_waiters: Mutex<HashMap<String, oneshot::Sender<()>>>,
}

struct Page {
    session: String,
    target: String,
}

/// 전용 프로필에 x.com 로그인 세션이 없을 때
pub const NOT_LOGGED_IN: &str = "not logged in";

pub struct Browser {
    cdp: Arc<Cdp>,
    child: tokio::process::Child,
    home: Page,
    detail: Page,
    profile: Page,
    shared: Arc<Shared>,
    origin: String,
}

impl Browser {
    /// Chrome 을 띄우고 홈 타임라인을 연다. 로그인이 안 되어 있으면 Chrome 을 닫고 Err(NOT_LOGGED_IN)
    pub async fn open(config: &BrowserConfig, events: UnboundedSender<Event>) -> Result<Browser, String> {
        std::fs::create_dir_all(&config.profile_dir).map_err(|e| format!("{}: {e}", config.profile_dir.display()))?;
        let pipes = Pipes::new().map_err(|e| e.to_string())?;
        let (read, write) = pipes.child_fds();
        let mut command = tokio::process::Command::new(&config.chrome);
        command
            .args(CHROME_SWITCHES)
            .arg(format!("--user-data-dir={}", config.profile_dir.display()))
            .arg("--remote-debugging-pipe")
            .arg("about:blank")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            // 우리가 끝나면 Chrome 도 끝낸다 (close() 를 못 부르고 끝났을 때)
            .kill_on_drop(true);
        // SAFETY: exec 직전 자식 프로세스에서 dup2 만 부른다 (async-signal-safe)
        unsafe {
            command.pre_exec(move || Pipes::install_in_child(read, write));
        }
        let child = command.spawn().map_err(|e| format!("cannot start Chrome ({}): {e}", config.chrome.display()))?;
        let (cdp, cdp_events) = Cdp::connect(pipes).map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared::default());

        let first = first_page_target(&cdp).await?;
        let home = attach(&cdp, first).await?;
        // 탭을 새로 열면 최소화가 풀리므로, 상세용·프로필용 탭도 최소화하기 전에 미리 연다.
        // 홈 탭의 스크롤 위치를 잃지 않으려고 상세·프로필은 따로 둔다
        let detail = new_page(&cdp).await?;
        let profile = new_page(&cdp).await?;
        if !config.show {
            let window = cdp.call(None, "Browser.getWindowForTarget", json!({ "targetId": home.target })).await?;
            let bounds = json!({ "windowId": window["windowId"], "bounds": { "windowState": "minimized" } });
            cdp.call(None, "Browser.setWindowBounds", bounds).await?;
        }

        let roles = HashMap::from([
            (home.session.clone(), Role::Home),
            (detail.session.clone(), Role::Detail),
            (profile.session.clone(), Role::Profile),
        ]);
        tokio::spawn(watch_events(cdp.clone(), cdp_events, roles, shared.clone(), events));

        let mut browser = Browser { cdp, child, home, detail, profile, shared, origin: config.origin.clone() };
        let home_url = format!("{}/home", config.origin);
        let session = browser.home.session.clone();
        browser.goto(&session, &home_url).await?;
        tokio::time::sleep(LOGIN_REDIRECT_WAIT).await;
        let url = browser.evaluate(&session, "location.href").await?;
        if config.is_login_url(url.as_str().unwrap_or_default()) {
            browser.close().await;
            return Err(NOT_LOGGED_IN.into());
        }
        browser.center(&session).await?;
        Ok(browser)
    }

    /// 페이지를 옮기고 DOMContentLoaded 까지 기다린다 (사람이 주소를 여는 것과 같다)
    async fn goto(&self, session: &str, url: &str) -> Result<(), String> {
        let ready = self.dom_waiter(session);
        let result = self.cdp.call(Some(session), "Page.navigate", json!({ "url": url })).await?;
        if let Some(error) = result.get("errorText").and_then(Value::as_str).filter(|e| !e.is_empty()) {
            return Err(format!("{error} at {url}"));
        }
        // 같은 문서 안 이동(해시 등)이면 DOMContentLoaded 가 오지 않는다
        if result.get("loaderId").is_none() {
            return Ok(());
        }
        wait(ready, NAVIGATION_TIMEOUT, &format!("timed out loading {url}")).await
    }

    async fn reload(&self, session: &str) -> Result<(), String> {
        let ready = self.dom_waiter(session);
        self.cdp.call(Some(session), "Page.reload", json!({})).await?;
        wait(ready, NAVIGATION_TIMEOUT, "timed out reloading").await
    }

    fn dom_waiter(&self, session: &str) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        self.shared.dom_waiters.lock().expect("dom_waiters").insert(session.to_owned(), tx);
        rx
    }

    /// 페이지 스크립트와 섞이지 않는 따로 된 실행 환경(isolated world)에서 읽기만 한다 (Playwright 와 같음)
    async fn evaluate(&self, session: &str, expression: &str) -> Result<Value, String> {
        let tree = self.cdp.call(Some(session), "Page.getFrameTree", json!({})).await?;
        let frame = tree["frameTree"]["frame"]["id"].clone();
        let world = self
            .cdp
            .call(Some(session), "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": "lurkx" }))
            .await?;
        let params = json!({
            "expression": expression,
            "contextId": world["executionContextId"],
            "returnByValue": true,
            "awaitPromise": true,
        });
        let result = self.cdp.call(Some(session), "Runtime.evaluate", params).await?;
        if let Some(e) = result.get("exceptionDetails") {
            return Err(e["exception"]["description"].as_str().unwrap_or("evaluate failed").to_owned());
        }
        Ok(result["result"]["value"].clone())
    }

    async fn mouse(&self, session: &str, params: Value) -> Result<(), String> {
        self.cdp.call(Some(session), "Input.dispatchMouseEvent", params).await.map(drop)
    }

    /// 마우스를 화면 가운데로 (휠을 굴릴 자리)
    async fn center(&self, session: &str) -> Result<(), String> {
        self.mouse(session, json!({ "type": "mouseMoved", "x": VIEWPORT.0 / 2.0, "y": VIEWPORT.1 / 2.0 })).await
    }

    async fn wheel(&self, session: &str) -> Result<(), String> {
        let (x, y) = (VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0);
        self.mouse(session, json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": WHEEL_STEP_PX })).await
    }

    /// 사람이 누르는 것과 같은 클릭: 요소 가운데로 마우스를 옮기고 누르고 뗀다. 요소가 나올 때까지 잠깐 기다린다
    async fn click(&self, session: &str, selector: &str, index: usize) -> Result<(), String> {
        let selector = serde_json::to_string(selector).expect("string");
        let expression = format!(
            "(() => {{ const el = document.querySelectorAll({selector})[{index}]; if (!el) return null; \
             el.scrollIntoViewIfNeeded(); const r = el.getBoundingClientRect(); \
             return {{ x: r.x + r.width / 2, y: r.y + r.height / 2 }}; }})()"
        );
        let deadline = tokio::time::Instant::now() + CLICK_TIMEOUT;
        let point = loop {
            let point = self.evaluate(session, &expression).await?;
            if !point.is_null() {
                break point;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(format!("not found: {selector} [{index}]"));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        let (x, y) = (point["x"].clone(), point["y"].clone());
        self.mouse(session, json!({ "type": "mouseMoved", "x": x, "y": y })).await?;
        let press = json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 });
        self.mouse(session, press).await?;
        let release =
            json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 });
        self.mouse(session, release).await
    }

    /// 페이지에서 지금 선택된 홈 탭 (찾지 못하면 None)
    pub async fn current_tab(&self) -> Option<HomeTab> {
        let selector = serde_json::to_string(TAB_SELECTOR).expect("string");
        let expression = format!(
            "(() => {{ const t = document.querySelectorAll({selector}); if (t.length < 2) return null; \
             return t[1].getAttribute('aria-selected') === 'true'; }})()"
        );
        match self.evaluate(&self.home.session, &expression).await.ok()? {
            Value::Bool(true) => Some(HomeTab::Following),
            Value::Bool(false) => Some(HomeTab::ForYou),
            _ => None,
        }
    }

    async fn wait_for(&self, counter: &AtomicUsize, since: usize, limit: Duration) {
        let deadline = tokio::time::Instant::now() + limit;
        while counter.load(Ordering::SeqCst) == since && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// 휠을 굴려 다음 페이지를 부른다 (바닥에 닿으면 페이지가 스스로 다음 페이지를 요청한다)
    async fn scroll_for_more(&self, session: &str, counter: &AtomicUsize) -> Result<usize, String> {
        let start = counter.load(Ordering::SeqCst);
        for _ in 0..MAX_WHEEL_STEPS {
            if counter.load(Ordering::SeqCst) != start {
                break;
            }
            self.wheel(session).await?;
            tokio::time::sleep(WHEEL_STEP_INTERVAL).await;
        }
        // 요청이 나간 뒤 응답이 늦게 올 수 있으니 잠깐 더 기다린다
        self.wait_for(counter, start, RESPONSE_WAIT).await;
        Ok(counter.load(Ordering::SeqCst) - start)
    }

    async fn more(&self) -> Result<Outcome, String> {
        let session = self.home.session.clone();
        Ok(Outcome::Pages(self.scroll_for_more(&session, &self.shared.pages).await?))
    }

    async fn refresh(&self) -> Result<Outcome, String> {
        let session = self.home.session.clone();
        self.reload(&session).await?;
        self.center(&session).await?;
        Ok(Outcome::Done)
    }

    /// 사람이 탭을 누르는 것과 같은 클릭. 페이지가 해당 타임라인을 스스로 요청한다
    async fn switch_tab(&self, tab: HomeTab) -> Result<Outcome, String> {
        let session = self.home.session.clone();
        let start = self.shared.pages.load(Ordering::SeqCst);
        let index = if tab == HomeTab::Following { 1 } else { 0 };
        self.click(&session, TAB_SELECTOR, index).await?;
        self.center(&session).await?;
        self.wait_for(&self.shared.pages, start, RESPONSE_WAIT).await;
        Ok(Outcome::Pages(self.shared.pages.load(Ordering::SeqCst) - start))
    }

    /// 트윗 페이지를 상세용 탭에서 열고 TweetDetail 응답(본문 + 답글)을 돌려준다
    async fn detail(&self, id: &str, screen_name: &str) -> Result<Outcome, String> {
        let (tx, rx) = oneshot::channel();
        *self.shared.detail_waiter.lock().expect("detail_waiter") = Some(tx);
        let url = format!("{}/{screen_name}/status/{id}", self.origin);
        self.goto(&self.detail.session, &url).await?;
        let body = wait(rx, DETAIL_TIMEOUT, "no replies received (timed out)").await?;
        Ok(Outcome::Body(body))
    }

    /// 사람이 프로필을 여는 것과 같은 페이지 이동. 페이지가 글 목록을 스스로 요청한다
    async fn profile(&self, screen_name: &str) -> Result<Outcome, String> {
        *self.shared.profile_name.lock().expect("profile_name") = screen_name.to_owned();
        let start = self.shared.profile_pages.load(Ordering::SeqCst);
        let session = self.profile.session.clone();
        self.goto(&session, &format!("{}/{screen_name}", self.origin)).await?;
        self.center(&session).await?;
        self.wait_for(&self.shared.profile_pages, start, PROFILE_TIMEOUT).await;
        Ok(Outcome::Pages(self.shared.profile_pages.load(Ordering::SeqCst) - start))
    }

    /// 그 사람의 이전 글을 더 불러온다. 프로필 탭이 다른 사람을 보고 있으면 먼저 그 사람으로 다시 연다
    async fn more_profile(&self, screen_name: &str) -> Result<Outcome, String> {
        let open = self.shared.profile_name.lock().expect("profile_name").clone();
        if !open.eq_ignore_ascii_case(screen_name) {
            self.profile(screen_name).await?;
        }
        let session = self.profile.session.clone();
        Ok(Outcome::Pages(self.scroll_for_more(&session, &self.shared.profile_pages).await?))
    }

    /// Chrome 을 정상 종료한다 (쿠키 등이 프로필에 저장되게). 안 끝나면 강제로
    pub async fn close(&mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(3), self.cdp.call(None, "Browser.close", json!({}))).await;
        if tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
    }
}

async fn wait<T>(rx: oneshot::Receiver<T>, limit: Duration, message: &str) -> Result<T, String> {
    match tokio::time::timeout(limit, rx).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err("browser closed".into()),
        Err(_) => Err(message.to_owned()),
    }
}

/// Chrome 이 처음 연 탭 (about:blank). 뜨는 데 시간이 걸리므로 잠깐 기다린다
async fn first_page_target(cdp: &Cdp) -> Result<String, String> {
    for _ in 0..100 {
        let targets = cdp.call(None, "Target.getTargets", json!({})).await?;
        let page = targets["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["type"] == "page")
            .and_then(|t| t["targetId"].as_str());
        if let Some(id) = page {
            return Ok(id.to_owned());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("Chrome opened no page".into())
}

async fn new_page(cdp: &Cdp) -> Result<Page, String> {
    let created = cdp.call(None, "Target.createTarget", json!({ "url": "about:blank" })).await?;
    attach(cdp, created["targetId"].as_str().unwrap_or_default().to_owned()).await
}

/// 페이지에 붙어서 Playwright 가 하던 설정을 한다: 응답 관찰, 화면 크기, 포커스 흉내
/// (최소화된 창의 뒤쪽 탭이어도 홈 탭이 visible 로 동작해 무한 스크롤이 돈다)
async fn attach(cdp: &Cdp, target: String) -> Result<Page, String> {
    let attached = cdp.call(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
    let session = attached["sessionId"].as_str().ok_or("attach failed")?.to_owned();
    let s = Some(session.as_str());
    cdp.call(s, "Page.enable", json!({})).await?;
    cdp.call(s, "Runtime.enable", json!({})).await?;
    cdp.call(s, "Network.enable", json!({})).await?;
    cdp.call(s, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true })).await?;
    let metrics = json!({
        "width": VIEWPORT.0,
        "height": VIEWPORT.1,
        "deviceScaleFactor": 0,
        "mobile": false,
        "screenOrientation": { "angle": 0, "type": "landscapePrimary" },
    });
    cdp.call(s, "Emulation.setDeviceMetricsOverride", metrics).await?;
    Ok(Page { session, target })
}

/// 페이지가 받은 응답 중 필요한 것만 본문을 읽어 넘긴다. 요청은 건드리지 않는다
async fn watch_events(
    cdp: Arc<Cdp>,
    mut cdp_events: UnboundedReceiver<CdpEvent>,
    roles: HashMap<String, Role>,
    shared: Arc<Shared>,
    events: UnboundedSender<Event>,
) {
    // 응답 헤더를 받은 요청: 본문이 다 오면(loadingFinished) 읽는다
    let mut wanted: HashMap<String, (Role, String)> = HashMap::new();
    while let Some(e) = cdp_events.recv().await {
        let Some(role) = e.session.as_ref().and_then(|s| roles.get(s)).copied() else { continue };
        let session = e.session.clone().unwrap_or_default();
        match e.method.as_str() {
            "Page.domContentEventFired" => {
                if let Some(tx) = shared.dom_waiters.lock().expect("dom_waiters").remove(&session) {
                    let _ = tx.send(());
                }
            }
            "Network.responseReceived" => {
                let response = &e.params["response"];
                let ok = response["status"].as_u64().is_some_and(|s| (200..300).contains(&s));
                let Some(op) = response["url"].as_str().and_then(operation_name) else { continue };
                let interesting = match role {
                    Role::Home => HOME_OPERATIONS.contains(&op),
                    Role::Profile => PROFILE_OPERATIONS.contains(&op),
                    Role::Detail => op == "TweetDetail",
                };
                if ok
                    && interesting
                    && let Some(id) = e.params["requestId"].as_str()
                {
                    wanted.insert(id.to_owned(), (role, op.to_owned()));
                }
            }
            "Network.loadingFailed" => {
                if let Some(id) = e.params["requestId"].as_str() {
                    wanted.remove(id);
                }
            }
            "Network.loadingFinished" => {
                let Some((role, op)) = e.params["requestId"].as_str().and_then(|id| wanted.remove(id)) else {
                    continue;
                };
                let request = e.params["requestId"].clone();
                let (cdp, shared, events) = (cdp.clone(), shared.clone(), events.clone());
                tokio::spawn(async move {
                    match response_body(&cdp, &session, request).await {
                        Ok(body) => deliver(role, &op, body, &shared, &events),
                        Err(message) => {
                            let _ = events.send(Event::System {
                                message: format!("response skipped: {message}"),
                                level: "WARN ",
                            });
                        }
                    }
                });
            }
            _ => {}
        }
    }
    let _ = events.send(Event::System { message: "browser closed".into(), level: "ERROR" });
}

async fn response_body(cdp: &Cdp, session: &str, request: Value) -> Result<Value, String> {
    let r = cdp.call(Some(session), "Network.getResponseBody", json!({ "requestId": request })).await?;
    let text = r["body"].as_str().unwrap_or_default();
    let bytes = if r["base64Encoded"] == true {
        base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| e.to_string())?
    } else {
        text.as_bytes().to_vec()
    };
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn deliver(role: Role, op: &str, body: Value, shared: &Shared, events: &UnboundedSender<Event>) {
    match role {
        Role::Home => {
            let tab = if op == "HomeLatestTimeline" { HomeTab::Following } else { HomeTab::ForYou };
            let _ = events.send(Event::Home { tab, body });
            shared.pages.fetch_add(1, Ordering::SeqCst);
        }
        Role::Profile => {
            let name = shared.profile_name.lock().expect("profile_name").clone();
            if name.is_empty() {
                return;
            }
            let _ = events.send(Event::Profile { name, body });
            shared.profile_pages.fetch_add(1, Ordering::SeqCst);
        }
        Role::Detail => {
            if let Some(tx) = shared.detail_waiter.lock().expect("detail_waiter").take() {
                let _ = tx.send(body);
            }
        }
    }
}

/// 로그인 창을 기다리는 동안 보여줄 안내 (로그 줄 모양)
pub fn login_notice(retry: bool) -> Vec<String> {
    vec![
        if retry {
            "still not logged in — opening the login window again".into()
        } else {
            "no x.com session found — opening the login window".into()
        },
        "1. log in to x.com in the Chrome window".into(),
        "2. when the home timeline shows, quit that Chrome with Cmd+Q (closing the window is not enough)".into(),
        "feed-worker continues automatically · Ctrl+C to cancel".into(),
    ]
}

/// 로그인은 자동화 없이 일반 Chrome 을 같은 전용 프로필로 띄워서 사람이 직접 한다.
/// Google 계정 로그인은 자동화된 브라우저(navigator.webdriver)를 거부하기 때문.
/// 사용자가 그 Chrome 을 종료(Cmd+Q)하면 세션이 프로필에 남는다. 우리가 먼저 끝나면 그 창도 닫는다
pub async fn login(config: &BrowserConfig, say: impl Fn(String)) -> Result<(), String> {
    std::fs::create_dir_all(&config.profile_dir).map_err(|e| e.to_string())?;
    say("log in on the opened Chrome window, then quit it with Cmd+Q".into());
    tokio::process::Command::new(&config.chrome)
        .arg(format!("--user-data-dir={}", config.profile_dir.display()))
        .args(["--no-first-run", "--no-default-browser-check"])
        .arg(format!("{}/login", config.origin))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|e| format!("cannot start Chrome ({}): {e}", config.chrome.display()))?;
    say(format!("session saved to {}", config.profile_dir.display()));
    Ok(())
}

/// 실제 x.com (최소화된 Chrome)
pub struct BrowserBackend {
    config: BrowserConfig,
    events: UnboundedSender<Event>,
    browser: Option<Browser>,
}

impl BrowserBackend {
    pub fn new(config: BrowserConfig, events: UnboundedSender<Event>) -> Self {
        BrowserBackend { config, events, browser: None }
    }
}

impl Backend for BrowserBackend {
    /// 숨은 Chrome 으로 연결한다. 로그인이 안 되어 있으면 로그인 창을 띄우고, 닫히면 다시 시도한다
    async fn start(&mut self) -> Result<Option<HomeTab>, String> {
        for attempt in 0.. {
            match Browser::open(&self.config, self.events.clone()).await {
                Ok(browser) => {
                    let tab = browser.current_tab().await;
                    self.browser = Some(browser);
                    return Ok(tab);
                }
                Err(e) if e == NOT_LOGGED_IN => {
                    let _ = self.events.send(Event::Notice(Some(login_notice(attempt > 0))));
                    let events = self.events.clone();
                    login(&self.config, move |message| {
                        let _ = events.send(Event::System { message, level: "INFO " });
                    })
                    .await?;
                    let _ = self.events.send(Event::Notice(None));
                    let _ = self.events.send(Event::System { message: "starting feed worker".into(), level: "INFO " });
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }

    async fn handle(&mut self, command: Command) -> Result<Outcome, String> {
        let b = self.browser.as_ref().ok_or("not connected")?;
        match command {
            Command::More => b.more().await,
            Command::Refresh { profile: Some(name) } | Command::Profile(name) => b.profile(&name).await,
            Command::Refresh { profile: None } => b.refresh().await,
            Command::SwitchTab(tab) => b.switch_tab(tab).await,
            Command::Detail { id, screen_name } => b.detail(&id, &screen_name).await,
            Command::MoreProfile(name) => b.more_profile(&name).await,
        }
    }

    async fn close(&mut self) {
        if let Some(mut b) = self.browser.take() {
            b.close().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_names_from_graphql_urls() {
        assert_eq!(operation_name("https://x.com/i/api/graphql/abc-_1/HomeTimeline?variables=1"), Some("HomeTimeline"));
        assert_eq!(operation_name("https://x.com/i/api/graphql/abc/TweetDetail"), Some("TweetDetail"));
        assert_eq!(operation_name("https://x.com/home"), None);
        assert_eq!(operation_name("https://x.com/i/api/graphql/abc/"), None);
    }

    #[test]
    fn login_urls() {
        let c =
            BrowserConfig { chrome: PathBuf::new(), profile_dir: PathBuf::new(), show: false, origin: X_ORIGIN.into() };
        assert!(c.is_login_url("https://x.com/login"));
        assert!(c.is_login_url("https://x.com/i/flow/login?redirect_after_login=%2Fhome"));
        assert!(c.is_login_url("https://x.com/"));
        assert!(!c.is_login_url("https://x.com/home"));
        assert!(!c.is_login_url("https://x.com/loginfo"));
    }
}
