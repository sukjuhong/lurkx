// raw 모드 stdin 입력을 키 이름으로 나눈다. 한 번의 data 이벤트에 키가 여러 개 들어올 수 있다(빠른 입력, 붙여넣기).
const CSI_NAMES: Record<string, string> = {
  '\x1b[A': 'up', '\x1b[B': 'down', '\x1b[C': 'right', '\x1b[D': 'left',
  '\x1bOA': 'up', '\x1bOB': 'down', '\x1bOC': 'right', '\x1bOD': 'left',
  '\x1b[Z': 'shift-tab', '\x1b[H': 'home', '\x1b[F': 'end', '\x1b[5~': 'pageup', '\x1b[6~': 'pagedown',
};
const CONTROL_NAMES: Record<string, string> = {
  '\r': 'enter', '\n': 'enter', '\x7f': 'backspace', '\b': 'backspace',
  '\x03': 'ctrl-c', '\x04': 'ctrl-d', '\x15': 'ctrl-u', '\x07': 'ctrl-g', '\t': 'tab', ' ': 'space',
};

// SGR 마우스: ESC [ < 버튼 ; x ; y M(누름) / m(뗌). x, y 는 1부터
const MOUSE = /^\x1b\[<(\d+);(\d+);(\d+)([Mm])$/;
const WHEEL_UP = 64;
const WHEEL_DOWN = 65;
const LEFT_BUTTON = 0;
// 마우스 옆 '뒤로' 버튼 (버튼 8). 터미널이 넘겨줄 때만 온다
const BACK_BUTTON = 128;

/**
 * 휠은 wheelup / wheeldown, 왼쪽 버튼을 누른 것은 click:x:y, 마우스 옆 뒤로 버튼을 누른 것은 mouseback,
 * 나머지(뗌·드래그·오른쪽·가운데 버튼·Shift 등과 함께)는 mouse.
 * 오른쪽 버튼은 쓰지 않는다: 대부분의 터미널이 자기 메뉴를 함께 띄워서, 메뉴 뒤에서 화면이 바뀌게 된다
 */
function mouseKey(button: number, x: number, y: number, press: boolean): string {
  if (button === WHEEL_UP) return 'wheelup';
  if (button === WHEEL_DOWN) return 'wheeldown';
  if (!press) return 'mouse';
  if (button === LEFT_BUTTON) return `click:${x}:${y}`;
  if (button === BACK_BUTTON) return 'mouseback';
  return 'mouse';
}

/** click:x:y 키의 좌표 (1부터). 클릭이 아니면 null */
export function parseClick(key: string): { x: number; y: number } | null {
  const m = /^click:(\d+):(\d+)$/.exec(key);
  return m ? { x: Number(m[1]), y: Number(m[2]) } : null;
}

/**
 * 상태 표시줄 오른쪽 안내(`j/k enter q:back ?:help`)에서 col(0부터) 위치의 항목이 가리키는 키.
 * `q:back` 처럼 `키:설명` 이면 그 키, `enter` 는 enter. `j/k` 처럼 여러 키를 묶은 것은 누를 수 없다.
 */
export function hintKeyAt(hints: string, col: number): string | null {
  for (const m of hints.matchAll(/\S+/g)) {
    const token = m[0];
    if (col < m.index || col >= m.index + token.length) continue;
    if (token === 'enter') return 'enter';
    const k = /^([^:\s]+):\S/.exec(token)?.[1];
    return k && (k.length === 1 || k === 'enter') ? k : null;
  }
  return null;
}

export function parseKeys(s: string): string[] {
  const keys: string[] = [];
  let i = 0;
  while (i < s.length) {
    if (s[i] === '\x1b') {
      if (s[i + 1] === '[' || s[i + 1] === 'O') {
        // 제어 시퀀스: 파라미터 뒤에 0x40–0x7e 범위의 마지막 바이트
        let j = i + 2;
        while (j < s.length && !(s.charCodeAt(j) >= 0x40 && s.charCodeAt(j) <= 0x7e)) j++;
        const seq = s.slice(i, j + 1);
        const mouse = MOUSE.exec(seq);
        keys.push(mouse ? mouseKey(Number(mouse[1]), Number(mouse[2]), Number(mouse[3]), mouse[4] === 'M') : (CSI_NAMES[seq] ?? 'unknown'));
        i = j + 1;
        continue;
      }
      keys.push('esc');
      i++;
      continue;
    }
    const ch = String.fromCodePoint(s.codePointAt(i)!);
    keys.push(CONTROL_NAMES[ch] ?? ch);
    i += ch.length;
  }
  return keys;
}
