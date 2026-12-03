//! lurkx — x.com 홈 타임라인을 로그처럼 보여준다.
//!   lurkx               최소화된 Chrome 으로 타임라인 보기 (기본, 터미널 화면)
//!   lurkx login         로그인 창 띄우기 (계정을 바꿀 때. 처음 실행하면 로그인이 안 되어 있을 때 자동으로 뜬다)
//!   lurkx --show        브라우저 창을 최소화하지 않고 보기 (디버깅)
//!   lurkx --bridge      확장 모드: 평소 쓰는 Chrome 의 x.com 탭에서 받기 (스트림 출력)
//!   lurkx update        설치한 실행 파일을 GitHub Releases 의 최신 버전으로 바꾸기
//!   lurkx --demo        개발 모드: Chrome·x.com 없이 합성 데이터로 띄우기
//!   lurkx --version     버전
//!   --oneline           스트림 출력에서 트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//!   --dump              받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
//! 출력이 터미널이면 화면을 직접 그리고(app.rs), 파이프로 보내면 로그 줄로 흘려 쓴다(feed.rs).
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use lurkx::app::{App, Options, idle_seconds};
use lurkx::browser::{BrowserBackend, BrowserConfig};
use lurkx::demo::DemoBackend;
use lurkx::feed::Feed;
use lurkx::image::{Painter, clear_images, detect_image_protocol, fetch_image};
use lurkx::keys::parse_keys;
use lurkx::paths::{data_dir, migrate_data_dir};
use lurkx::watcher::{Command, Event, serve};
use lurkx::welcome::welcome_seen;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::terminal;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 데모 응답이 오는 데 걸리는 시간 (실제 x.com 흉내)
const DEMO_DELAY: Duration = Duration::from_millis(600);
const DEMO_SEED: u32 = 1;
/// 끝낼 때 브라우저가 정상 종료(세션 저장)하기를 기다리는 시간. 넘으면 강제로 끝낸다
const CLOSE_WAIT: Duration = Duration::from_secs(10);

struct Args {
    demo: bool,
    dump: bool,
    oneline: bool,
    show: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| raw.iter().any(|a| a == flag);
    if has("--version") || has("-v") {
        println!("lurkx {VERSION}");
        return ExitCode::SUCCESS;
    }
    let args = Args { demo: has("--demo"), dump: has("--dump"), oneline: has("--oneline"), show: has("--show") };
    let result = match raw.first().map(String::as_str) {
        Some("update") => run_update().await,
        _ if has("--bridge") => run_bridge(&args).await,
        command => run(&args, command == Some("login")).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", lurkx::render::render_system(&e, false, "ERROR"));
            ExitCode::FAILURE
        }
    }
}

async fn run(args: &Args, login: bool) -> Result<(), String> {
    // 개발 모드는 데이터 폴더(로그인 프로필·첫 실행 기록)를 건드리지 않는다
    if !args.demo {
        migrate_data_dir()?;
    }
    if login {
        let feed = Feed::new(std::io::stdout().is_terminal(), false, 100);
        return lurkx::browser::login(&BrowserConfig::from_env(false), |m| println!("{}", feed.system(&m, "INFO ")))
            .await;
    }
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        run_tui(args).await
    } else {
        run_stream(args).await
    }
}

async fn run_update() -> Result<(), String> {
    let options = lurkx::update::UpdateOptions::from_env()?;
    lurkx::update::update(&options, |line| println!("{line}")).await.map(drop)
}

/// 확장 모드: 확장 프로그램이 보내는 응답을 로그 줄로 흘려 쓴다. Ctrl+C 로 끝낸다
async fn run_bridge(args: &Args) -> Result<(), String> {
    migrate_data_dir()?;
    let style = std::io::stdout().is_terminal();
    let mut feed = Feed::new(style, args.oneline, 100);
    let (tx, mut rx) = unbounded_channel();
    let listener = lurkx::bridge::bind().await?;
    let mut server = tokio::spawn(lurkx::bridge::serve(listener, tx));
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let (host, port) = (lurkx::bridge::BRIDGE_HOST, lurkx::bridge::BRIDGE_PORT);
    println!("{}", feed.system(&format!("listening on {host}:{port}"), "INFO "));
    loop {
        tokio::select! {
            Some(received) = rx.recv() => {
                // 터미널 크기를 바꿀 수 있으니 출력할 때마다 폭을 다시 읽는다
                feed.width = terminal::size().map_or(100, |(w, _)| w as usize);
                let lines = match received {
                    Ok(capture) => {
                        if args.dump {
                            lurkx::feed::dump(capture.captured_at, &capture.operation, &capture.body);
                        }
                        feed.ingest(&capture.body)
                    }
                    Err(message) => vec![feed.system(&message, "WARN ")],
                };
                let mut out = std::io::stdout().lock();
                if lines.iter().try_for_each(|l| writeln!(out, "{l}")).is_err() {
                    return Ok(());
                }
            }
            result = &mut server => {
                return result.map_err(|e| e.to_string())?;
            }
            _ = interrupt.recv() => return Ok(()),
        }
    }
}

/// x.com 쪽(최소화된 Chrome, 또는 데모)을 띄운다
fn start_backend(args: &Args, commands: UnboundedReceiver<Command>, events: UnboundedSender<Event>) -> JoinHandle<()> {
    if args.demo {
        let backend = DemoBackend::new(DEMO_SEED, DEMO_DELAY, events.clone());
        tokio::spawn(serve(backend, commands, events))
    } else {
        let backend = BrowserBackend::new(BrowserConfig::from_env(args.show), events.clone());
        tokio::spawn(serve(backend, commands, events))
    }
}

/// 명령 채널이 닫힌 뒤 브라우저가 정상 종료하기를 잠깐 기다린다.
/// 아직 연결 전(로그인 창을 기다리는 중 등)이면 기다리지 않는다: 런타임이 끝나며 Chrome 도 끝낸다(kill_on_drop)
async fn finish(backend: Option<JoinHandle<()>>, connected: bool) {
    if let Some(handle) = backend {
        if connected {
            let _ = tokio::time::timeout(CLOSE_WAIT, handle).await;
        } else {
            handle.abort();
        }
    }
}

/// 파이프로 출력할 때: 받는 대로 로그 줄로 흘려 쓴다. Ctrl+C 로 끝낸다
async fn run_stream(args: &Args) -> Result<(), String> {
    let style = std::io::stdout().is_terminal();
    let width = terminal::size().map_or(100, |(w, _)| w as usize);
    let mut feed = Feed::new(style, args.oneline, width);
    let (commands, commands_rx) = unbounded_channel::<Command>();
    let (events, mut events_rx) = unbounded_channel();
    let mut out = std::io::stdout();
    // 받는 쪽이 닫히면(| head 등) 끝낸다
    let mut print = |lines: &[String]| lines.iter().try_for_each(|l| writeln!(out, "{l}")).is_ok();
    print(&[feed.system("starting feed worker", "INFO ")]);
    let backend = start_backend(args, commands_rx, events);
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let mut terminate = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut connected = false;
    loop {
        let written = tokio::select! {
            event = events_rx.recv() => match event {
                Some(Event::Connected(_)) => {
                    connected = true;
                    print(&[feed.system("connected", "INFO ")])
                }
                Some(Event::Home { tab, body }) => {
                    if args.dump {
                        lurkx::feed::dump(lurkx::render::now_ms(), tab.operation(), &body);
                    }
                    print(&feed.ingest(&body))
                }
                Some(Event::Profile { body, .. }) => {
                    if args.dump {
                        lurkx::feed::dump(lurkx::render::now_ms(), "UserTweets", &body);
                    }
                    print(&feed.ingest(&body))
                }
                Some(Event::System { message, level }) => print(&[feed.system(&message, level)]),
                Some(Event::Notice(Some(lines))) => print(&lines.iter().map(|l| feed.system(l, "INFO ")).collect::<Vec<_>>()),
                Some(Event::Notice(None) | Event::Done(_)) => true,
                None => break,
            },
            _ = interrupt.recv() => break,
            _ = terminate.recv() => break,
        };
        if !written {
            break;
        }
    }
    drop(commands);
    finish(Some(backend), connected).await;
    Ok(())
}

/// 화면 그리기(ratatui) 밖에서 터미널에 직접 쓴다 (이미지)
fn write_out(text: &str) {
    if text.is_empty() {
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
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
    let (images_tx, mut images_rx) = unbounded_channel::<(String, Result<Vec<u8>, String>)>();
    let mut commands_rx = Some(commands_rx);
    let mut backend = None;
    let mut connected = false;

    let _guard = TerminalGuard::enter().map_err(|e| e.to_string())?;
    let mut terminal = Terminal::new(CrosstermBackend::new(std::io::stdout())).map_err(|e| e.to_string())?;
    let size = terminal.size().map_err(|e| e.to_string())?;
    let mut app = App::new(options, commands, size.width, size.height);
    let protocol = detect_image_protocol(|k| std::env::var(k).ok());
    app.image = protocol;
    let mut painter = Painter::new(protocol);
    let mut resized = false;
    spawn_stdin_reader(keys_tx);
    let mut resize = signal(SignalKind::window_change()).map_err(|e| e.to_string())?;
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut hangup = signal(SignalKind::hangup()).map_err(|e| e.to_string())?;

    let result = loop {
        // 첫 실행 안내를 확인한 뒤에 연결한다 (로그인 창이 뜨기 전에 위험 안내를 먼저 읽게)
        if app.ready()
            && let Some(rx) = commands_rx.take()
        {
            backend = Some(start_backend(args, rx, events.clone()));
        }
        if app.quit {
            break Ok(());
        }
        if app.dirty {
            app.dirty = false;
            if let Ok(size) = terminal.size() {
                (app.cols, app.rows) = (size.width, size.height);
            }
            let screen = app.view();
            // 이미지 자리가 바뀌면 그려 둔 이미지를 지우고 화면을 통째로 다시 그린다
            if let Some(clear) = painter.before_draw(&screen.images, std::mem::take(&mut resized), Instant::now()) {
                write_out(clear);
                // terminal.clear() 는 쓰지 않는다: 지우기 전에 커서 위치를 터미널에 물어보는데(ESC[6n),
                // 그 대답은 stdin 을 읽는 스레드가 먼저 가져가 버려 시간 초과로 끝난다.
                // 같은 크기로 resize 하면 커서를 묻지 않고 화면을 지우고 다음 그리기에서 전부 다시 그린다
                let area = ratatui::layout::Rect::new(0, 0, app.cols, app.rows);
                if let Err(e) = terminal.resize(area) {
                    break Err(e.to_string());
                }
            }
            let drawn = terminal
                .draw(|frame| {
                    let area = frame.area();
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
                .map_err(|e| e.to_string());
            if let Err(e) = drawn {
                break Err(e);
            }
        }
        let deadline = app.next_deadline().unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
        let paint_at = painter.due.unwrap_or(deadline);
        tokio::select! {
            () = tokio::time::sleep_until(paint_at.into()), if painter.due.is_some() => {
                let (out, fetch) = painter.paint_due();
                write_out(&out);
                for url in fetch {
                    let tx = images_tx.clone();
                    tokio::spawn(async move {
                        let result = fetch_image(&url).await;
                        let _ = tx.send((url, result));
                    });
                }
            }
            Some((url, result)) = images_rx.recv() => {
                let (out, error) = painter.loaded(&url, result);
                write_out(&out);
                if let Some(message) = error {
                    app.system(&message, "WARN ");
                }
            }
            Some(keys) = keys_rx.recv() => {
                for key in keys {
                    app.on_key(&key);
                    if app.quit {
                        break;
                    }
                }
            }
            Some(event) = events_rx.recv() => {
                connected |= matches!(event, Event::Connected(_));
                app.on_event(event);
            }
            _ = resize.recv() => {
                resized = true;
                app.dirty = true;
            }
            _ = term.recv() => break Ok(()),
            _ = hangup.recv() => break Ok(()),
            () = tokio::time::sleep_until(deadline.into()) => app.on_tick(Instant::now()),
        }
    };
    // 화면을 먼저 되돌리고 브라우저를 닫는다 (명령 채널은 app 과 함께 닫힌다)
    write_out(clear_images(protocol));
    drop(_guard);
    drop(app);
    finish(backend, connected).await;
    result
}
