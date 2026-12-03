//! 브라우저 연결(browser.rs)을 x.com 없이 확인한다.
//! 127.0.0.1 에 x.com 흉내 서버(탭, 무한 스크롤, GraphQL 응답은 데모 데이터)를 띄우고,
//! 실제 Chrome 을 임시 프로필·최소화 창으로 띄워 명령을 하나씩 보낸다.
//!   cargo run --example browser-check            (--show: 창을 보이게)
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lurkx::browser::{Browser, BrowserBackend, BrowserConfig, NOT_LOGGED_IN};
use lurkx::demo::{DemoData, detail_body, home_body, profile_body};
use lurkx::parse::{parse_conversation, parse_timeline};
use lurkx::render::now_ms;
use lurkx::watcher::{Command, Event, HomeTab, Outcome, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>fake x</title>
<style>body{margin:0;font:14px sans-serif} .row{height:120px;border-bottom:1px solid #ccc}</style>
<div data-testid="primaryColumn">
  <div role="tablist" id="tabs" style="display:none">
    <div role="tab" aria-selected="true" style="display:inline-block;padding:10px">For you</div>
    <div role="tab" aria-selected="false" style="display:inline-block;padding:10px">Following</div>
  </div>
  <div id="list"></div>
</div>
<script>
const path = location.pathname;
const list = document.getElementById('list');
let op, query = '', loading = false;
if (path === '/home') {
  op = 'HomeTimeline';
  const tabs = document.querySelectorAll('[role=tab]');
  document.getElementById('tabs').style.display = 'block';
  tabs.forEach((t, i) => t.addEventListener('click', () => {
    tabs.forEach((u, j) => u.setAttribute('aria-selected', String(i === j)));
    op = i === 1 ? 'HomeLatestTimeline' : 'HomeTimeline';
    list.innerHTML = '';
    load();
  }));
} else if (/^\/[^/]+\/status\/\d+$/.test(path)) {
  op = 'TweetDetail'; query = '?id=' + path.split('/')[3];
} else {
  op = 'UserTweets'; query = '?name=' + path.slice(1);
}
async function load() {
  if (loading) return;
  loading = true;
  const r = await fetch('/i/api/graphql/abc123/' + op + query);
  await r.json();
  for (let i = 0; i < 10; i++) { const d = document.createElement('div'); d.className = 'row'; list.appendChild(d); }
  loading = false;
}
load();
if (op !== 'TweetDetail') addEventListener('scroll', () => {
  if (innerHeight + scrollY > document.body.scrollHeight - 300) load();
});
</script>"#;

struct Server {
    data: Mutex<DemoData>,
    logged_in: AtomicBool,
    /// 받은 GraphQL 요청 (오퍼레이션 이름)
    requests: Mutex<Vec<String>>,
}

async fn serve_http(listener: TcpListener, server: Arc<Server>) {
    loop {
        let Ok((mut socket, _)) = listener.accept().await else { return };
        let server = server.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            let mut n = 0;
            while !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                match socket.read(&mut buf[n..]).await {
                    Ok(0) | Err(_) => return,
                    Ok(m) => n += m,
                }
            }
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let target = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (path, query) = target.split_once('?').unwrap_or((&target, ""));
            let params: HashMap<&str, &str> = query.split('&').filter_map(|p| p.split_once('=')).collect();
            let (status, kind, body) = route(&server, path, &params);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });
    }
}

fn route(server: &Server, path: &str, params: &HashMap<&str, &str>) -> (&'static str, &'static str, String) {
    if let Some(op) = path.strip_prefix("/i/api/graphql/abc123/") {
        server.requests.lock().unwrap().push(op.to_owned());
        let mut data = server.data.lock().unwrap();
        let body = match op {
            "HomeTimeline" => home_body(data.page("for-you", 20, None)),
            "HomeLatestTimeline" => home_body(data.page("following", 20, None)),
            "UserTweets" => {
                let user = data.user(params.get("name").copied().unwrap_or_default());
                match user {
                    Some(u) => profile_body(data.page(&format!("@{}", u.0), 10, Some(u))),
                    None => return ("404 Not Found", "application/json", "{}".into()),
                }
            }
            "TweetDetail" => detail_body(data.conversation(params.get("id").copied().unwrap_or_default())),
            _ => return ("404 Not Found", "text/plain", String::new()),
        };
        return ("200 OK", "application/json", body.to_string());
    }
    if path == "/home" && !server.logged_in.load(Ordering::SeqCst) {
        // 로그인 안 된 x.com 처럼 클라이언트에서 로그인 페이지로 보낸다
        return ("200 OK", "text/html", "<script>location.replace('/i/flow/login')</script>".into());
    }
    if path == "/favicon.ico" {
        return ("404 Not Found", "text/plain", String::new());
    }
    ("200 OK", "text/html; charset=utf-8", PAGE.into())
}

fn check(name: &str, ok: bool, detail: String) -> bool {
    println!("{} {name}: {detail}", if ok { "ok  " } else { "FAIL" });
    ok
}

/// 다음 Done 까지 오는 이벤트를 모은다
async fn until_done(events: &mut UnboundedReceiver<Event>) -> (Vec<Event>, Result<Outcome, String>) {
    let mut seen = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(60), events.recv()).await {
            Ok(Some(Event::Done(result))) => return (seen, result),
            Ok(Some(event)) => seen.push(event),
            Ok(None) => return (seen, Err("events closed".into())),
            Err(_) => return (seen, Err("no Done in 60s".into())),
        }
    }
}

fn home_tweets(events: &[Event]) -> (usize, Vec<HomeTab>) {
    let mut n = 0;
    let mut tabs = Vec::new();
    for e in events {
        if let Event::Home { tab, body } = e {
            n += parse_timeline(body).len();
            tabs.push(*tab);
        }
    }
    (n, tabs)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let show = std::env::args().any(|a| a == "--show");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = Arc::new(Server {
        data: Mutex::new(DemoData::new(7, now_ms)),
        logged_in: AtomicBool::new(false),
        requests: Mutex::default(),
    });
    tokio::spawn(serve_http(listener, server.clone()));

    let profile: PathBuf = std::env::temp_dir().join(format!("lurkx-browser-check-{}", std::process::id()));
    let mut config = BrowserConfig::from_env(show);
    config.profile_dir = profile.clone();
    config.origin = origin.clone();
    println!("fake x.com at {origin}, profile {}", profile.display());
    let mut all = true;

    // 1) 로그인 안 됨 → NOT_LOGGED_IN, Chrome 은 닫힌다
    let (tx, _rx) = unbounded_channel();
    let started = Instant::now();
    let result = Browser::open(&config, tx).await.map(drop);
    all &= check("logged out", result == Err(NOT_LOGGED_IN.into()), format!("{result:?} in {:?}", started.elapsed()));

    // 2) 로그인 됨: serve 로 명령을 하나씩
    server.logged_in.store(true, Ordering::SeqCst);
    let (commands, commands_rx) = unbounded_channel();
    let (events_tx, mut events) = unbounded_channel();
    let backend = BrowserBackend::new(config.clone(), events_tx.clone());
    let task = tokio::spawn(serve(backend, commands_rx, events_tx));

    let started = Instant::now();
    let mut first = Vec::new();
    let connected = loop {
        match tokio::time::timeout(Duration::from_secs(60), events.recv()).await {
            Ok(Some(Event::Connected(tab))) => break Some(tab),
            Ok(Some(Event::System { message, level })) => {
                println!("     system {level} {message}");
                if level == "ERROR" {
                    break None;
                }
            }
            Ok(Some(e)) => first.push(e),
            _ => break None,
        }
    };
    all &=
        check("connect", connected == Some(Some(HomeTab::ForYou)), format!("{connected:?} in {:?}", started.elapsed()));
    // 첫 페이지는 연결 전후로 온다
    tokio::time::sleep(Duration::from_millis(500)).await;
    while let Ok(e) = events.try_recv() {
        first.push(e);
    }
    let (n, tabs) = home_tweets(&first);
    all &= check("first page", n == 20 && tabs == [HomeTab::ForYou], format!("{n} tweets {tabs:?}"));

    let mut send = async |command: Command| {
        let started = Instant::now();
        commands.send(command.clone()).unwrap();
        let (seen, result) = until_done(&mut events).await;
        println!(
            "     {command:?} → {:?} in {:?}",
            result.as_ref().map(|o| match o {
                Outcome::Body(_) => "Body".to_string(),
                other => format!("{other:?}"),
            }),
            started.elapsed()
        );
        // 실제 사용처럼 명령 사이 간격
        tokio::time::sleep(Duration::from_millis(1500)).await;
        (seen, result)
    };

    let (seen, result) = send(Command::More).await;
    let (n, _) = home_tweets(&seen);
    all &= check("more (wheel scroll)", result == Ok(Outcome::Pages(1)) && n == 20, format!("{result:?}, {n} tweets"));

    let (seen, result) = send(Command::SwitchTab(HomeTab::Following)).await;
    let (n, tabs) = home_tweets(&seen);
    all &= check(
        "switch tab (click)",
        result == Ok(Outcome::Pages(1)) && tabs == [HomeTab::Following],
        format!("{result:?}, {n} tweets {tabs:?}"),
    );

    let id = first
        .iter()
        .find_map(|e| match e {
            Event::Home { body, .. } => parse_timeline(body).into_iter().find(|t| t.retweeted_by.is_none()),
            _ => None,
        })
        .unwrap();
    let (_, result) = send(Command::Detail { id: id.id.clone(), screen_name: id.author.screen_name.clone() }).await;
    let ok = match &result {
        Ok(Outcome::Body(body)) => parse_conversation(body, &id.id).focal.is_some_and(|t| t.id == id.id),
        _ => false,
    };
    all &= check("detail (navigate)", ok, id.id.clone());

    let (seen, result) = send(Command::Profile("alice".into())).await;
    let names: Vec<_> = seen
        .iter()
        .filter_map(|e| if let Event::Profile { name, .. } = e { Some(name.clone()) } else { None })
        .collect();
    all &= check("profile", result == Ok(Outcome::Pages(1)) && names == ["alice"], format!("{result:?} {names:?}"));

    let (_, result) = send(Command::MoreProfile("alice".into())).await;
    all &= check("more profile", result == Ok(Outcome::Pages(1)), format!("{result:?}"));

    let (_, result) = send(Command::Profile("nobody_here".into())).await;
    all &= check("missing profile", result == Ok(Outcome::Pages(0)), format!("{result:?}"));

    let (_, result) = send(Command::Refresh { profile: None }).await;
    all &= check("refresh (reload)", result == Ok(Outcome::Done), format!("{result:?}"));

    println!("     graphql requests: {:?}", server.requests.lock().unwrap());

    // 3) 정상 종료: 명령 채널을 닫으면 Browser.close
    drop(commands);
    let started = Instant::now();
    let closed = tokio::time::timeout(Duration::from_secs(15), task).await.is_ok();
    all &= check("close", closed, format!("{:?}", started.elapsed()));
    let lock = profile.join("SingletonLock");
    all &= check("profile unlocked", std::fs::symlink_metadata(&lock).is_err(), lock.display().to_string());

    let _ = std::fs::remove_dir_all(&profile);
    println!("{}", if all { "ALL OK" } else { "SOME FAILED" });
    std::process::exit(if all { 0 } else { 1 });
}
