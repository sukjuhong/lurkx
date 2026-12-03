//! raw 모드 stdin 입력을 키 이름으로 나눈다. 한 번 읽은 입력에 키가 여러 개 들어올 수 있다(빠른 입력, 붙여넣기).
//! crossterm 의 이벤트 읽기를 쓰지 않고 직접 나누는 이유: 마우스 옆 뒤로 버튼(128)을 crossterm 이 넘겨주지 않는다.

fn csi_name(seq: &str) -> Option<&'static str> {
    Some(match seq {
        "\x1b[A" | "\x1bOA" => "up",
        "\x1b[B" | "\x1bOB" => "down",
        "\x1b[C" | "\x1bOC" => "right",
        "\x1b[D" | "\x1bOD" => "left",
        "\x1b[Z" => "shift-tab",
        "\x1b[H" => "home",
        "\x1b[F" => "end",
        "\x1b[5~" => "pageup",
        "\x1b[6~" => "pagedown",
        _ => return None,
    })
}

fn control_name(c: char) -> Option<&'static str> {
    Some(match c {
        '\r' | '\n' => "enter",
        '\x7f' | '\x08' => "backspace",
        '\x03' => "ctrl-c",
        '\x04' => "ctrl-d",
        '\x15' => "ctrl-u",
        '\x07' => "ctrl-g",
        '\t' => "tab",
        ' ' => "space",
        _ => return None,
    })
}

const WHEEL_UP: u32 = 64;
const WHEEL_DOWN: u32 = 65;
const LEFT_BUTTON: u32 = 0;
/// 마우스 옆 '뒤로' 버튼 (버튼 8). 터미널이 넘겨줄 때만 온다
const BACK_BUTTON: u32 = 128;

/// SGR 마우스: ESC [ < 버튼 ; x ; y M(누름) / m(뗌). x, y 는 1부터
fn parse_mouse(seq: &str) -> Option<(u32, u32, u32, bool)> {
    let rest = seq.strip_prefix("\x1b[<")?;
    let (body, press) = match rest.strip_suffix('M') {
        Some(b) => (b, true),
        None => (rest.strip_suffix('m')?, false),
    };
    let mut parts = body.split(';').map(|p| p.parse::<u32>().ok());
    let (b, x, y) = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some((b, x, y, press))
}

/// 휠은 wheelup / wheeldown, 왼쪽 버튼을 누른 것은 click:x:y, 마우스 옆 뒤로 버튼을 누른 것은 mouseback,
/// 나머지(뗌·드래그·오른쪽·가운데 버튼·Shift 등과 함께)는 mouse.
/// 오른쪽 버튼은 쓰지 않는다: 대부분의 터미널이 자기 메뉴를 함께 띄워서, 메뉴 뒤에서 화면이 바뀌게 된다
fn mouse_key(button: u32, x: u32, y: u32, press: bool) -> String {
    match button {
        WHEEL_UP => "wheelup".into(),
        WHEEL_DOWN => "wheeldown".into(),
        _ if !press => "mouse".into(),
        LEFT_BUTTON => format!("click:{x}:{y}"),
        BACK_BUTTON => "mouseback".into(),
        _ => "mouse".into(),
    }
}

/// click:x:y 키의 좌표 (1부터). 클릭이 아니면 None
pub fn parse_click(key: &str) -> Option<(u16, u16)> {
    let (x, y) = key.strip_prefix("click:")?.split_once(':')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// 상태 표시줄 오른쪽 안내(`j/k enter q:back ?:help`)에서 col(0부터) 위치의 항목이 가리키는 키.
/// `q:back` 처럼 `키:설명` 이면 그 키, `enter` 는 enter. `j/k` 처럼 여러 키를 묶은 것은 누를 수 없다.
pub fn hint_key_at(hints: &str, col: usize) -> Option<String> {
    let mut start = 0;
    for token in hints.split(' ') {
        let end = start + token.chars().count();
        if !token.is_empty() && col >= start && col < end {
            if token == "enter" {
                return Some("enter".into());
            }
            let (k, rest) = token.split_once(':')?;
            if k.is_empty() || rest.is_empty() {
                return None;
            }
            return (k.chars().count() == 1 || k == "enter").then(|| k.to_owned());
        }
        start = end + 1;
    }
    None
}

pub fn parse_keys(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut keys = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\x1b' {
            if matches!(chars.get(i + 1), Some('[' | 'O')) {
                // 제어 시퀀스: 파라미터 뒤에 0x40–0x7e 범위의 마지막 바이트
                let mut j = i + 2;
                while j < chars.len() && !('\x40'..='\x7e').contains(&chars[j]) {
                    j += 1;
                }
                let end = (j + 1).min(chars.len());
                let seq: String = chars[i..end].iter().collect();
                keys.push(match parse_mouse(&seq) {
                    Some((b, x, y, press)) => mouse_key(b, x, y, press),
                    None => csi_name(&seq).unwrap_or("unknown").into(),
                });
                i = end;
                continue;
            }
            keys.push("esc".into());
            i += 1;
            continue;
        }
        keys.push(control_name(c).map_or_else(|| c.to_string(), str::to_owned));
        i += 1;
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_click_back_button_and_ignored_buttons() {
        assert_eq!(parse_keys("\x1b[<0;12;5M"), ["click:12:5"]);
        assert_eq!(parse_click("click:12:5"), Some((12, 5)));
        assert_eq!(parse_click("j"), None);
        assert_eq!(parse_keys("\x1b[<128;1;1M"), ["mouseback"]);
        // 오른쪽(2), 뗌, 드래그(32), 가운데(1), Shift+클릭(4)
        assert_eq!(
            parse_keys("\x1b[<2;1;1M\x1b[<0;1;1m\x1b[<32;1;1M\x1b[<1;1;1M\x1b[<4;1;1M"),
            ["mouse", "mouse", "mouse", "mouse", "mouse"]
        );
    }

    #[test]
    fn status_hint_clicks() {
        let hints = "j/k enter q:back ?:help ";
        assert_eq!(hint_key_at(hints, 0), None); // j/k
        assert_eq!(hint_key_at(hints, 4), Some("enter".into()));
        assert_eq!(hint_key_at(hints, 10), Some("q".into()));
        assert_eq!(hint_key_at(hints, 17), Some("?".into()));
        assert_eq!(hint_key_at(hints, 3), None); // 공백
        assert_eq!(hint_key_at("enter:continue q:quit ", 2), Some("enter".into()));
        assert_eq!(hint_key_at("p:show photos ", 7), None); // 설명의 일부
    }

    #[test]
    fn split_keys_arrows_esc_wheel_many_at_once() {
        assert_eq!(parse_keys("jjk"), ["j", "j", "k"]);
        assert_eq!(parse_keys("\x1b[A\x1b[B\x1bOC"), ["up", "down", "right"]);
        assert_eq!(parse_keys("\x1b"), ["esc"]);
        assert_eq!(parse_keys("\x1b[<64;1;1M\x1b[<65;1;1M"), ["wheelup", "wheeldown"]);
        assert_eq!(parse_keys("\r\x7f\x03 \t"), ["enter", "backspace", "ctrl-c", "space", "tab"]);
        assert_eq!(parse_keys("한글"), ["한", "글"]);
        assert_eq!(parse_keys("\x1b[9~"), ["unknown"]);
    }
}
