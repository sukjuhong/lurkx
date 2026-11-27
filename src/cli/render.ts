// Tweet → 평범한 애플리케이션 로그
//
// 기본(여러 줄): 스택트레이스처럼 헤더 한 줄 + 들여쓴 본문
//   2026-11-27 10:38:55.924 INFO  [feed-worker] @alice media=1
//       첫 줄
//       둘째 줄
// --oneline: 한 줄 (원문 줄바꿈은 ⏎)
import type { Tweet } from './tweet.ts';
import { wrap } from './width.ts';

const pad = (n: number, w = 2) => String(n).padStart(w, '0');
const INDENT = '    ';
const MIN_BODY_WIDTH = 20;
const QUOTE_MAX = 120;

export function formatTimestamp(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ` +
    `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
}

export interface RenderOptions {
  /** ANSI 스타일 사용 (TTY 일 때). 색은 쓰지 않고 흐리게/굵게만 */
  style: boolean;
  /** 터미널 폭 */
  width: number;
  oneline: boolean;
}

const dim = (s: string, o: RenderOptions) => (o.style ? `\x1b[2m${s}\x1b[0m` : s);
const bold = (s: string, o: RenderOptions) => (o.style ? `\x1b[1m${s}\x1b[0m` : s);

/** 장식용 유니코드(𝐊𝐈 𝐒𝐄𝐎, 전각 문자 등)를 일반 글자로, 빈 줄 여러 개는 하나로 */
export function cleanText(s: string): string {
  return s.normalize('NFKC').replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
}

const oneLine = (s: string) => s.replace(/\s*\n\s*/g, ' ⏎ ');
const truncate = (s: string, n: number) => (s.length > n ? s.slice(0, n) + '…' : s);

export function renderTweet(t: Tweet, o: RenderOptions): string {
  const header = `${formatTimestamp(t.createdAt)} INFO  [feed-worker]`;
  const who = [`@${t.author.screenName}`];
  if (t.retweetedBy) who.push(`via=@${t.retweetedBy}`);
  if (t.mediaCount > 0) who.push(`media=${t.mediaCount}`);
  const text = cleanText(t.text);
  // 인용문은 짧게: 한 줄 모드에선 ⏎, 여러 줄 모드에선 공백으로 이어 붙인다
  const flatten = o.oneline ? oneLine : (s: string) => s.replace(/\s*\n\s*/g, ' ');
  const quote = t.quoted ? `@${t.quoted.screenName}: ${truncate(flatten(cleanText(t.quoted.text)), QUOTE_MAX)}` : null;

  if (o.oneline) {
    let line = `${who.join(' ')}: ${oneLine(text)}`;
    if (quote) line += ` quote=${quote}`;
    return `${dim(header, o)} ${line}`;
  }

  const bodyWidth = Math.max(MIN_BODY_WIDTH, o.width - INDENT.length);
  const lines = [`${dim(header, o)} ${bold(who[0], o)}${who.length > 1 ? ' ' + dim(who.slice(1).join(' '), o) : ''}`];
  if (text) lines.push(...wrap(text, bodyWidth).map((l) => INDENT + l));
  if (quote) lines.push(...wrap(`> ${quote}`, bodyWidth).map((l) => INDENT + dim(l, o)));
  return lines.join('\n');
}

export function renderSystem(message: string, o: Pick<RenderOptions, 'style'>, level = 'INFO '): string {
  return `${dim(formatTimestamp(new Date()), o as RenderOptions)} ${level} [bootstrap] ${message}`;
}
