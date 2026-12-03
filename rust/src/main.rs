//! lurkx — x.com 홈 타임라인을 로그처럼 보여준다.
//!   lurkx --demo        개발 모드: Chrome·x.com 없이 합성 데이터로 띄우기
//!   lurkx --version     버전
//!   --oneline           스트림 출력에서 트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//!   --dump              받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
//! 출력이 터미널이면 화면을 직접 그리고(app.rs), 파이프로 보내면 로그 줄로 흘려 쓴다(feed.rs).
//! 실제 x.com 연결(브라우저)·login·update 는 아직 TS 버전에만 있다 (#27 3·4단계).
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use lurkx::app::{App, Options, idle_seconds};
use lurkx::demo::DemoBackend;
use lurkx::feed::Feed;
use lurkx::keys::parse_keys;
use lurkx::paths::data_dir;
use lurkx::watcher::{Command, Event, serve};
use lurkx::welcome::welcome_seen;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::terminal;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 데모 응답이 오는 데 걸리는 시간 (실제 x.com 흉내)
const DEMO_DELAY: Duration = Duration::from_millis(600);
const DEMO_SEED: u32 = 1;
const NOT_PORTED: &str =
    "connecting to x.com is not ported to Rust yet (#27) — run with --demo, or use the TypeScript version";

struct Args {
    demo: bool,
    dump: bool,
    oneline: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| raw.iter().any(|a| a == flag);
    if has("--version") || has("-v") {
        println!("lurkx {VERSION}");
        return ExitCode::SUCCESS;
    }
    if let Some(command @ ("update" | "login")) = raw.first().map(String::as_str) {
        eprintln!("lurkx {command}: not ported to Rust yet (#27) — use the TypeScript version");
        return ExitCode::FAILURE;
    }
    let args = Args { demo: has("--demo"), dump: has("--dump"), oneline: has("--oneline") };
    let result = if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        run_tui(&args).await
    } else {
        run_stream(&args).await
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", lurkx::render::render_system(&e, false, "ERROR"));
            ExitCode::FAILURE
        }
    }
}

/// x.com 쪽을 띄운다 (지금은 데모만). 띄우지 못하면 false
fn start_backend(demo: bool, commands: UnboundedReceiver<Command>, events: UnboundedSender<Event>) -> bool {
    if !demo {
        return false;
    }
    let backend = DemoBackend::new(DEMO_SEED, DEMO_DELAY, events.clone());
    tokio::spawn(serve(backend, commands, events));
    true
}

/// 파이프로 출력할 때: 받는 대로 로그 줄로 흘려 쓴다. Ctrl+C 로 끝낸다
async fn run_stream(args: &Args) -> Result<(), String> {
    let style = std::io::stdout().is_terminal();
    let width = terminal::size().map_or(100, |(w, _)| w as usize);
    let mut feed = Feed::new(style, args.oneline, width);
    let (_commands, commands_rx) = unbounded_channel();
    let (events, mut events_rx) = unbounded_channel();
    let mut out = std::io::stdout();
    // 받는 쪽이 닫히면(| head 등) 끝낸다
    let mut print = |lines: &[String]| lines.iter().try_for_each(|l| writeln!(out, "{l}")).is_ok();
    print(&[feed.system("starting feed worker", "INFO ")]);
    if !start_backend(args.demo, commands_rx, events) {
        return Err(NOT_PORTED.into());
    }
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    loop {
        let written = tokio::select! {
            event = events_rx.recv() => match event {
                Some(Event::Connected(_)) => print(&[feed.system("connected", "INFO ")]),
                Some(Event::Home { body, .. } | Event::Profile { body, .. }) => print(&feed.ingest(&body)),
                Some(Event::System { message, level }) => print(&[feed.system(&message, level)]),
                Some(Event::Done(_)) => true,
                None => return Ok(()),
            },
            _ = interrupt.recv() => return Ok(()),
        };
        if !written {
            return Ok(());
        }
    }
}

/// 대체 화면·raw 모드를 켜고, 끝날 때(패닉 포함) 되돌린다
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> std::io::Result<Self> {
        terminal::enable_raw_mode()?;
        // 대체 화면, 커서 숨김, 마우스 클릭·휠(SGR) 받기. 움직임까지 받는 모드(1003)는 켜지 않는다
        print!("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[2J");
        std::io::stdout().flush()?;
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous(info);
        }));
        Ok(TerminalGuard)
    }
}

fn restore_terminal() {
    print!("\x1b[?1000l\x1b[?1006l\x1b[?25h\x1b[?1049l");
    let _ = std::io::stdout().flush();
    let _ = terminal::disable_raw_mode();
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// stdin 을 읽어 키 이름으로 나눠 보낸다. 읽기가 막히므로 따로 스레드에서
fn spawn_stdin_reader(keys: UnboundedSender<Vec<String>>) {
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buf = [0u8; 4096];
        // 여러 바이트 글자가 읽기 경계에 걸리면 다음 읽기와 이어 붙인다
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let n = match stdin.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            pending.extend_from_slice(&buf[..n]);
            let valid = match std::str::from_utf8(&pending) {
                Ok(s) => s.len(),
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                // 잘못된 바이트는 버린다
                Err(e) => e.valid_up_to() + e.error_len().unwrap_or(0),
            };
            let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
            pending.drain(..valid);
            if !text.is_empty() && keys.send(parse_keys(&text)).is_err() {
                return;
            }
        }
    });
}

async fn run_tui(args: &Args) -> Result<(), String> {
    let dir = data_dir();
    // 개발 모드는 데이터 폴더(첫 실행 기록)를 건드리지 않는다
    let welcome = !args.demo && !welcome_seen(&dir);
    let options = Options {
        dump: args.dump,
        demo: args.demo,
        idle_seconds: idle_seconds(std::env::var("TL_IDLE_SECONDS").ok().as_deref()),
        data_dir: dir,
        welcome,
    };
    let (commands, commands_rx) = unbounded_channel();
    let (events, mut events_rx) = unbounded_channel();
    let (keys_tx, mut keys_rx) = unbounded_channel();
    let mut commands_rx = Some(commands_rx);

    let _guard = TerminalGuard::enter().map_err(|e| e.to_string())?;
    let mut terminal = Terminal::new(CrosstermBackend::new(std::io::stdout())).map_err(|e| e.to_string())?;
    let size = terminal.size().map_err(|e| e.to_string())?;
    let mut app = App::new(options, commands, size.width, size.height);
    spawn_stdin_reader(keys_tx);
    let mut resize = signal(SignalKind::window_change()).map_err(|e| e.to_string())?;
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut hangup = signal(SignalKind::hangup()).map_err(|e| e.to_string())?;

    loop {
        // 첫 실행 안내를 확인한 뒤에 연결한다
        if app.ready()
            && let Some(rx) = commands_rx.take()
            && !start_backend(args.demo, rx, events.clone())
        {
            app.notice(Some(vec![NOT_PORTED.into()]));
        }
        if app.quit {
            return Ok(());
        }
        if app.dirty {
            app.dirty = false;
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    (app.cols, app.rows) = (area.width, area.height);
                    let screen = app.view();
                    let buf = frame.buffer_mut();
                    let status_row = screen.status.is_some().then(|| area.height.saturating_sub(1));
                    let body_rows = status_row.unwrap_or(area.height) as usize;
                    for (y, line) in screen.lines.iter().take(body_rows).enumerate() {
                        buf.set_line(0, y as u16, line, area.width);
                    }
                    if let (Some(row), Some(status)) = (status_row, &screen.status) {
                        buf.set_line(0, row, status, area.width);
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        let deadline = app.next_deadline().unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
        tokio::select! {
            Some(keys) = keys_rx.recv() => {
                for key in keys {
                    app.on_key(&key);
                    if app.quit {
                        break;
                    }
                }
            }
            Some(event) = events_rx.recv() => app.on_event(event),
            _ = resize.recv() => {
                if let Ok(size) = terminal.size() {
                    (app.cols, app.rows) = (size.width, size.height);
                }
                app.dirty = true;
            }
            _ = term.recv() => return Ok(()),
            _ = hangup.recv() => return Ok(()),
            () = tokio::time::sleep_until(deadline.into()) => app.on_tick(Instant::now()),
        }
    }
}
