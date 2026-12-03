//! 화면(app.rs)과 x.com 쪽(데모, 3단계에서 CDP 브라우저) 사이의 약속.
//!
//! 화면은 Command 를 하나씩 보내고, x.com 쪽은 하나를 끝내면 Done 을 돌려준다.
//! 그 사이에 받은 타임라인 응답은 Home·Profile 이벤트로 먼저 보낸다 (같은 채널이라 Done 보다 앞선다).
//! 요청 간격(1.5초)과 "한 번에 하나"는 화면 쪽 대기열(app.rs 의 enqueue)이 지킨다.
use std::future::Future;

use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HomeTab {
    ForYou,
    Following,
}

impl HomeTab {
    pub fn label(self) -> &'static str {
        match self {
            HomeTab::ForYou => "for-you",
            HomeTab::Following => "following",
        }
    }

    pub fn other(self) -> HomeTab {
        match self {
            HomeTab::ForYou => HomeTab::Following,
            HomeTab::Following => HomeTab::ForYou,
        }
    }

    /// 가로채는 GraphQL 오퍼레이션 이름 (--dump 파일 이름에 쓴다)
    pub fn operation(self) -> &'static str {
        match self {
            HomeTab::ForYou => "HomeTimeline",
            HomeTab::Following => "HomeLatestTimeline",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// 지금 탭의 다음(더 과거) 페이지
    More,
    /// 새로고침. 사람의 글을 보는 중이면 그 사람 페이지를 다시 연다
    Refresh {
        profile: Option<String>,
    },
    SwitchTab(HomeTab),
    /// 트윗 상세. 응답 본문을 Done(Body) 로 돌려준다
    Detail {
        id: String,
        screen_name: String,
    },
    /// 그 사람의 글 목록을 연다
    Profile(String),
    /// 그 사람의 다음 페이지. 다른 사람 페이지가 열려 있으면 먼저 그 사람으로 다시 연다
    MoreProfile(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// 받은 페이지 수 (0 이면 더 없음·없는 사람)
    Pages(usize),
    Body(Value),
    Done,
}

#[derive(Debug)]
pub enum Event {
    /// 연결됨. 페이지에서 지금 선택된 탭을 알면 함께
    Connected(Option<HomeTab>),
    Home {
        tab: HomeTab,
        body: Value,
    },
    Profile {
        name: String,
        body: Value,
    },
    /// 상태 표시줄 메시지 (level: "INFO " / "WARN " / "ERROR")
    System {
        message: String,
        level: &'static str,
    },
    Done(Result<Outcome, String>),
    /// 화면 가운데 안내를 띄운다 (로그인 창을 기다리는 동안). None 이면 지운다
    Notice(Option<Vec<String>>),
}

/// x.com 쪽 구현 (데모, CDP 브라우저)
pub trait Backend: Send + 'static {
    /// 연결 직후 (첫 페이지가 오기 시작한다). 지금 선택된 탭을 알면 돌려준다
    fn start(&mut self) -> impl Future<Output = Result<Option<HomeTab>, String>> + Send;
    fn handle(&mut self, command: Command) -> impl Future<Output = Result<Outcome, String>> + Send;
    /// 끝낼 때 (브라우저를 정상 종료해 세션을 저장한다)
    fn close(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// Command 를 하나씩 처리한다. 화면이 닫히면(채널이 끊기면) 정리하고 끝난다
pub async fn serve<B: Backend>(
    mut backend: B,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<Event>,
) {
    match backend.start().await {
        Ok(tab) => {
            let _ = events.send(Event::Connected(tab));
        }
        Err(message) => {
            let _ = events.send(Event::System { message, level: "ERROR" });
            backend.close().await;
            return;
        }
    }
    while let Some(command) = commands.recv().await {
        let result = backend.handle(command).await;
        if events.send(Event::Done(result)).is_err() {
            break;
        }
    }
    backend.close().await;
}
