// 첫 실행 안내: 계정 잠김 위험과 기본 키. 확인(Enter)하면 기록을 남겨 다음부터 보이지 않는다.
// 옆에서 봐도 눈에 띄지 않게 도움말(help.ts)처럼 man 페이지 모양으로 그린다.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DATA_DIR } from './paths.ts';
import { displayWidth, wrap } from './width.ts';

const SEEN_FILE = 'welcome-seen';

export function welcomeSeen(dir: string = DATA_DIR): boolean {
  return existsSync(join(dir, SEEN_FILE));
}

/** 기록하지 못해도(권한 등) 실행은 이어간다. 다음 실행에 안내가 한 번 더 나올 뿐이다 */
export function markWelcomeSeen(dir: string = DATA_DIR): void {
  try {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, SEEN_FILE), new Date().toISOString() + '\n');
  } catch {}
}

const SECTIONS: [title: string, paragraphs: string[]][] = [
  ['NAME', ['feed-worker — read this once before you start']],
  [
    'DESCRIPTION',
    ['Opens x.com in a minimized Google Chrome driven by automation and shows your timeline here as log lines.'],
  ],
  [
    'RISK',
    [
      'Reading x.com through an automated browser is a gray area under its terms of service. '
        + 'The chance of the account being locked is low, but not zero.',
    ],
  ],
  [
    'READ ONLY',
    [
      'Never likes, follows, posts or sends messages. Requests go out only when you move (scroll, open, refresh), one at a time, at human speed.',
      'Only the screen is disguised. Traffic to x.com is still visible to your network as usual.',
    ],
  ],
];

const KEYS: [key: string, description: string][] = [
  ['j / k', 'next / previous tweet'],
  ['Enter', 'open detail'],
  ['b', 'boss key: fake server log (press again to come back)'],
  ['?', 'all keys'],
  ['q', 'back / quit'],
];

const INDENT = '       ';
const KEY_WIDTH = 10;

/** man 페이지 모양의 안내 줄. 대문자로 시작하는 줄이 섹션 제목이다 */
export function welcomeView(width: number): string[] {
  const textWidth = Math.max(20, width - INDENT.length);
  const header = 'FEED-WORKER(7)';
  const center = 'Miscellaneous Information Manual';
  const gap = Math.floor((width - header.length * 2 - center.length) / 2);
  // 좁은 화면에서는 가운데 제목을 뺀다
  const lines = [gap >= 1 ? header + ' '.repeat(gap) + center + ' '.repeat(gap) + header : header];
  for (const [title, paragraphs] of SECTIONS) {
    lines.push('', title);
    paragraphs.forEach((p, i) => {
      if (i > 0) lines.push('');
      lines.push(...wrap(p, textWidth).map((l) => INDENT + l));
    });
  }
  lines.push('', 'KEYS');
  const descWidth = Math.max(20, width - INDENT.length - KEY_WIDTH);
  for (const [key, description] of KEYS) {
    const [first = '', ...rest] = wrap(description, descWidth);
    const pad = ' '.repeat(Math.max(1, KEY_WIDTH - displayWidth(key)));
    lines.push(`${INDENT}${key}${pad}${first}`, ...rest.map((l) => INDENT + ' '.repeat(KEY_WIDTH) + l));
  }
  lines.push('', ...wrap('Press Enter to continue. This page is shown only once. q to quit.', textWidth).map((l) => INDENT + l));
  return lines;
}
