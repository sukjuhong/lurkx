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
        // SGR 마우스: ESC [ < 버튼 ; x ; y M  (64 = 휠 위, 65 = 휠 아래)
        const mouse = /^\x1b\[<(\d+);\d+;\d+[Mm]$/.exec(seq);
        keys.push(mouse ? (mouse[1] === '64' ? 'wheelup' : mouse[1] === '65' ? 'wheeldown' : 'mouse') : (CSI_NAMES[seq] ?? 'unknown'));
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
