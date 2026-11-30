// ? 도움말. 키 목록은 여기 한 곳에서 관리한다 (README 의 키 표도 이 내용과 맞춘다).
// 화면은 man 페이지처럼 보이게 그린다.
import { displayWidth, wrap } from './width.ts';

export type HelpSection = 'feed' | 'input' | 'profile' | 'detail' | 'photo' | 'global';

interface Section {
  id: HelpSection;
  title: string;
  keys: [key: string, description: string][];
}

export const HELP: Section[] = [
  {
    id: 'feed',
    title: 'LIST',
    keys: [
      ['j / k', 'next / previous tweet (also ↓ / ↑, mouse wheel). j at the bottom loads more'],
      ['Ctrl+d / Ctrl+u', 'move 5 tweets down / up'],
      ['g / G', 'first / last tweet'],
      ['Enter', 'open detail'],
      ['f', 'switch for-you ↔ following'],
      ['m', 'load more (older tweets)'],
      ['r', 'refresh (new tweets are added on top)'],
      ['o', 'open the selected tweet in the browser'],
      ['/', 'search loaded tweets, then n / N for next / previous'],
      ['@', 'open someone\'s tweets: type an id, then Enter'],
      ['q', 'quit (back to home when viewing someone\'s tweets)'],
    ],
  },
  {
    id: 'input',
    title: 'INPUT LINE ( / and @ )',
    keys: [
      ['Enter', 'search / open'],
      ['Backspace', 'delete a character; on an empty line, cancel'],
      ['Ctrl+g', 'cancel'],
      ['/ then Enter', 'clear search highlight'],
    ],
  },
  {
    id: 'profile',
    title: 'SOMEONE\'S TWEETS ( @id )',
    keys: [
      ['j / k, Enter, /, m, r, o', 'same as LIST'],
      ['q', 'back to home timeline'],
    ],
  },
  {
    id: 'detail',
    title: 'DETAIL',
    keys: [
      ['j / k', 'scroll a line (Ctrl+d / Ctrl+u half page, g / G top / bottom)'],
      ['] / [', 'select a reply or in_reply_to tweet (also Tab / Shift+Tab)'],
      ['Enter', 'open the selected tweet (follow the thread)'],
      ['u', 'open the author\'s tweets'],
      ['p', 'show / hide previews under attachments'],
      ['P', 'view attachments full size'],
      ['o', 'open in the browser (the selected reply, if any)'],
      ['q', 'back one step (to the list from the first detail)'],
    ],
  },
  {
    id: 'photo',
    title: 'ATTACHMENTS ( P )',
    keys: [
      ['h / l', 'previous / next'],
      ['o', 'open in the browser (plays videos)'],
      ['q', 'back to detail'],
    ],
  },
  {
    id: 'global',
    title: 'ANYWHERE',
    keys: [
      ['b / Esc', 'boss key: fake server log ↔ back (on the input line, Esc only)'],
      ['click', 'select a tweet or reply; click it again (or double-click) to open'],
      ['click a hint', 'hints in the status bar such as q:back or ?:help work as keys; ‹ back at the bottom left goes back'],
      ['mouse back button', 'back, like q, if your terminal passes it on. Does nothing on the home list'],
      ['?', 'this help (q or ? to close)'],
      ['Ctrl+c', 'quit'],
    ],
  },
];

const ENV: [string, string][] = [
  ['TL_IDLE_SECONDS', 'switch to the boss screen after this many idle seconds (default 60, 0 = off)'],
  ['TL_IMAGE', 'force image protocol: iterm | kitty | none'],
];

const INDENT = '       ';
const KEY_WIDTH = 26;

export interface HelpView {
  lines: string[];
  /** 섹션 제목 줄 위치 */
  sections: Partial<Record<HelpSection, number>>;
}

/** man 페이지 모양의 도움말 줄. 섹션 제목은 굵게 그릴 수 있게 TUI 가 sections 로 찾는다 */
export function helpView(width: number): HelpView {
  const lines: string[] = [];
  const sections: HelpView['sections'] = {};
  const header = 'FEED-WORKER(1)';
  const center = 'General Commands Manual';
  const gap = Math.max(1, Math.floor((width - header.length * 2 - center.length) / 2));
  lines.push(header + ' '.repeat(gap) + center + ' '.repeat(gap) + header, '');
  lines.push('NAME', `${INDENT}feed-worker — tail and inspect worker events`, '');
  lines.push('KEYS');
  const descWidth = Math.max(20, width - INDENT.length - KEY_WIDTH);
  for (const s of HELP) {
    lines.push('');
    sections[s.id] = lines.length;
    lines.push(`   ${s.title}`);
    for (const [key, description] of s.keys) {
      const [first = '', ...rest] = wrap(description, descWidth);
      const pad = ' '.repeat(Math.max(1, KEY_WIDTH - displayWidth(key)));
      lines.push(`${INDENT}${key}${pad}${first}`, ...rest.map((l) => INDENT + ' '.repeat(KEY_WIDTH) + l));
    }
  }
  lines.push('', 'ENVIRONMENT');
  for (const [name, description] of ENV) {
    lines.push(`${INDENT}${name}`, ...wrap(description, Math.max(20, width - INDENT.length - 4)).map((l) => `${INDENT}    ${l}`));
  }
  return { lines, sections };
}
