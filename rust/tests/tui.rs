//! 실제 실행 파일을 가상 터미널(pty)에서 --demo 로 띄우고, 사람처럼 키·마우스를 넣고, 화면 글자를 확인한다.
//! 출력은 vt100 가상 화면에 먹여서 본다. 데이터 폴더는 임시 폴더라 x.com·네트워크·로그인 프로필에 닿지 않는다.
//!
//! 가상 화면은 커서 위치 질문(ESC[6n)에 대답하지 않는다. 앱이 이런 질문을 하면(예: ratatui 의 terminal.clear())
//! 시간 초과로 꺼지므로 그런 회귀도 여기서 드러난다.
use std::fs::File;
use std::io::{Read, Write};
use std::num::NonZero;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const COLS: u16 = 100;
const ROWS: u16 = 30;
/// 데모 응답은 0.6초 걸린다. 넉넉히 기다린다
const WAIT: Duration = Duration::from_secs(10);

struct Tui {
    child: Child,
    input: File,
    output: Receiver<Vec<u8>>,
    parser: vt100::Parser,
    _data_dir: TempDir,
}

struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Tui {
    fn start(name: &str) -> Tui {
        let data_dir = std::env::temp_dir().join(format!("lurkx-tui-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let (mut master, mut slave) = (0, 0);
        let mut size = libc::winsize { ws_row: ROWS, ws_col: COLS, ws_xpixel: 0, ws_ypixel: 0 };
        let r =
            unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
        assert_eq!(r, 0, "openpty: {}", std::io::Error::last_os_error());
        let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };

        let mut command = Command::new(env!("CARGO_BIN_EXE_lurkx"));
        command
            .arg("--demo")
            .env("TL_DATA_DIR", &data_dir)
            .env("TL_IMAGE", "none")
            .env("TERM", "xterm-256color")
            .env_remove("TL_IDLE_SECONDS")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave));
        // SAFETY: exec 직전 자식에서 시스템 호출만 한다. 새 세션을 만들고 pty 를 제어 터미널로 (창 크기 신호 등)
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = command.spawn().expect("spawn lurkx");
        drop(command);

        let mut reader = File::from(master.try_clone().unwrap());
        let (tx, output) = channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            // 자식이 끝나면 EIO 로 끝난다
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Tui {
            child,
            input: File::from(master),
            output,
            parser: vt100::Parser::new(NonZero::new(ROWS).unwrap(), NonZero::new(COLS).unwrap(), 0),
            _data_dir: TempDir(data_dir),
        }
    }

    fn pump(&mut self, limit: Duration) {
        if let Ok(bytes) = self.output.recv_timeout(limit) {
            self.parser.process(&bytes);
        }
        while let Ok(bytes) = self.output.try_recv() {
            self.parser.process(&bytes);
        }
    }

    fn screen(&self) -> String {
        self.parser.screen().contents()
    }

    fn row(&self, row: u16) -> String {
        self.parser.screen().contents_between(row, 0, row, COLS)
    }

    fn status(&self) -> String {
        self.row(ROWS - 1)
    }

    /// 화면이 조건을 만족할 때까지 기다린다
    fn wait_until(&mut self, what: &str, ok: impl Fn(&Tui) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !ok(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}\n--- screen ---\n{}", self.screen());
            if let Ok(Some(status)) = self.child.try_wait() {
                panic!("lurkx exited ({status}) while waiting for {what}\n--- screen ---\n{}", self.screen());
            }
            self.pump(Duration::from_millis(50));
        }
    }

    fn wait_for(&mut self, text: &str) {
        self.wait_until(text, |t| t.screen().contains(text));
    }

    fn send(&mut self, bytes: &str) {
        self.input.write_all(bytes.as_bytes()).unwrap();
        self.pump(Duration::from_millis(100));
    }

    /// 왼쪽 버튼 클릭 (SGR, 칸은 0부터)
    fn click(&mut self, col: u16, row: u16) {
        self.send(&format!("\x1b[<0;{};{}M\x1b[<0;{};{}m", col + 1, row + 1, col + 1, row + 1));
    }

    /// 화면에서 글자를 찾는다 (아래 줄부터). (칸, 줄)
    fn find(&self, text: &str) -> Option<(u16, u16)> {
        self.find_in(text, ROWS)
    }

    /// 상태 표시줄을 빼고 찾는다
    fn find_in_list(&self, text: &str) -> Option<(u16, u16)> {
        self.find_in(text, ROWS - 1)
    }

    fn find_in(&self, text: &str, rows: u16) -> Option<(u16, u16)> {
        (0..rows).rev().find_map(|row| {
            let line = self.row(row);
            let byte = line.find(text)?;
            Some((lurkx::width::display_width(&line[..byte]) as u16, row))
        })
    }

    /// 연결되고(상태 표시줄에 탭 이름) 데모 첫 페이지가 그려질 때까지.
    /// 첫 페이지가 연결 알림보다 먼저 오므로 둘 다 기다린다
    fn wait_ready(&mut self) {
        self.wait_until("first page", |t| t.status().contains("[for-you]") && t.tweet_rows().len() > 5);
    }

    /// 트윗 헤더 줄들 (시각 INFO [thread] @아이디 …)
    fn tweet_rows(&self) -> Vec<u16> {
        (0..ROWS - 1).filter(|&r| self.row(r).contains(" INFO  [")).collect()
    }

    fn quit(mut self) -> (Self, std::process::ExitStatus) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.pump(Duration::from_millis(50));
            if let Some(status) = self.child.try_wait().unwrap() {
                self.pump(Duration::from_millis(100));
                return (self, status);
            }
            assert!(Instant::now() < deadline, "lurkx did not exit\n{}", self.screen());
        }
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn list_detail_and_back() {
    let mut t = Tui::start("detail");
    t.wait_ready();
    // 처음에는 맨 아래(최신) 트윗이 골라져 있다: 반전
    t.send("\r");
    t.wait_for("event.id");
    t.wait_until("replies loaded", |t| t.screen().contains("replies:"));
    // 화면은 여러 번에 나눠 그려질 수 있어 상태 표시줄도 기다린다
    t.wait_until("detail status", |t| t.status().contains("q:back"));
    t.send("q");
    t.wait_until("back to list", |t| t.status().contains("feed-worker.log"));
}

#[test]
fn mouse_click_opens_detail_and_back_button_returns() {
    let mut t = Tui::start("mouse");
    t.wait_ready();
    let row = t.tweet_rows()[1];
    // 한 번 누르면 고르고, 다시 누르면 연다
    t.click(5, row);
    t.wait_until("selected", |t| t.parser.screen().cell(row, 5).is_some_and(|c| c.inverse()));
    t.click(5, row);
    t.wait_for("‹ back");
    let (col, back) = t.find("‹ back").expect("back button");
    t.click(col + 1, back);
    t.wait_until("back to list", |t| t.status().contains("feed-worker.log"));
}

#[test]
fn help_opens_and_closes() {
    let mut t = Tui::start("help");
    t.wait_ready();
    t.send("?");
    t.wait_for("Manual page feed-worker(1)");
    t.send("q");
    t.wait_until("back to list", |t| t.status().contains("feed-worker.log"));
}

#[test]
fn korean_search_jumps_and_underlines() {
    let mut t = Tui::start("search");
    t.wait_ready();
    t.send("/");
    t.wait_until("search input", |t| t.status().starts_with('/'));
    t.send("ㅋㅋ\r");
    t.wait_until("search result", |t| t.status().contains("/ㅋㅋ "));
    assert!(!t.status().contains("pattern not found"), "{}", t.status());
    // 찾은 글자에 밑줄
    t.wait_until("underlined match", |t| {
        t.find_in_list("ㅋㅋ").is_some_and(|(col, row)| t.parser.screen().cell(row, col).is_some_and(|c| c.underline()))
    });
}

#[test]
fn boss_key_hides_and_restores() {
    let mut t = Tui::start("boss");
    t.wait_ready();
    t.send("b");
    t.wait_until("boss screen", |t| t.screen().contains("[http-worker-") && !t.screen().contains("feed-worker.log"));
    t.send("b");
    t.wait_until("back to list", |t| t.status().contains("feed-worker.log"));
}

#[test]
fn quit_restores_terminal() {
    let mut t = Tui::start("quit");
    t.wait_ready();
    let s = t.parser.screen();
    assert!(s.alternate_screen() && s.hide_cursor());
    assert_ne!(s.mouse_protocol_mode(), vt100::MouseProtocolMode::None);
    t.send("q");
    let (t, status) = t.quit();
    assert!(status.success(), "{status}");
    let s = t.parser.screen();
    assert!(!s.alternate_screen(), "still in the alternate screen");
    assert!(!s.hide_cursor(), "cursor still hidden");
    assert_eq!(s.mouse_protocol_mode(), vt100::MouseProtocolMode::None, "mouse reporting still on");
}
