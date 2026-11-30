// Tweet → 평범한 애플리케이션 로그
//
// 기본(여러 줄): 스택트레이스처럼 헤더 한 줄 + 들여쓴 본문
//   2026-11-27 10:38:55.924 INFO  [feed-worker] @alice media=1
//       첫 줄
//       둘째 줄
// --oneline: 한 줄 (원문 줄바꿈은 ⏎)
import { tweetUrl, type Tweet } from './tweet.ts';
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
// NFKC 는 한글 자모(ㅋ U+314B)·반각 한글을 조합용 자모(ᄏ U+110F)로 바꿔서 ㅋㅋ 가 깨져 보인다. 그 범위는 건드리지 않는다
const KEEP_AS_IS = /([\u3130-\u318F\uFFA0-\uFFDC]+)/;

export function cleanText(s: string): string {
  return s
    .split(KEEP_AS_IS)
    .map((part, i) => (i % 2 === 1 ? part : part.normalize('NFKC')))
    .join('')
    .replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
}

const oneLine = (s: string) => s.replace(/\s*\n\s*/g, ' ⏎ ');
const truncate = (s: string, n: number) => (s.length > n ? s.slice(0, n) + '…' : s);

/** 스타일 없는 트윗 한 덩어리. 스트림 출력과 TUI 가 함께 쓴다 */
export interface TweetBlock {
  /** 타임스탬프·레벨·스레드명 (고정 폭) */
  prefix: string;
  /** @작성자 */
  who: string;
  /** via=@… media=N 등 */
  meta: string;
  body: string[];
  quote: string[];
}

export function tweetBlock(t: Tweet, width: number, thread = 'feed-worker'): TweetBlock {
  const meta: string[] = [];
  if (t.retweetedBy) meta.push(`via=@${t.retweetedBy}`);
  if (t.replyTo) meta.push(`reply_to=@${t.replyTo}`);
  if (t.mediaCount > 0) meta.push(`media=${t.mediaCount}`);
  const bodyWidth = Math.max(MIN_BODY_WIDTH, width - INDENT.length);
  const text = cleanText(t.text);
  const quote = t.quoted
    ? `> @${t.quoted.screenName}: ${truncate(cleanText(t.quoted.text).replace(/\s*\n\s*/g, ' '), QUOTE_MAX)}`
    : null;
  return {
    prefix: `${formatTimestamp(t.createdAt)} INFO  [${thread}]`,
    who: `@${t.author.screenName}`,
    meta: meta.join(' '),
    body: text ? wrap(text, bodyWidth).map((l) => INDENT + l) : [],
    quote: quote ? wrap(quote, bodyWidth).map((l) => INDENT + l) : [],
  };
}

export function renderTweet(t: Tweet, o: RenderOptions): string {
  if (o.oneline) {
    const header = `${formatTimestamp(t.createdAt)} INFO  [feed-worker]`;
    const who = [`@${t.author.screenName}`];
    if (t.retweetedBy) who.push(`via=@${t.retweetedBy}`);
    if (t.mediaCount > 0) who.push(`media=${t.mediaCount}`);
    let line = `${who.join(' ')}: ${oneLine(cleanText(t.text))}`;
    if (t.quoted) line += ` quote=@${t.quoted.screenName}: ${truncate(oneLine(cleanText(t.quoted.text)), QUOTE_MAX)}`;
    return `${dim(header, o)} ${line}`;
  }
  const b = tweetBlock(t, o.width);
  const lines = [`${dim(b.prefix, o)} ${bold(b.who, o)}${b.meta ? ' ' + dim(b.meta, o) : ''}`];
  lines.push(...b.body, ...b.quote.map((l) => dim(l, o)));
  return lines.join('\n');
}

const count = (n: number) => (n >= 10_000 ? `${(n / 1000).toFixed(n >= 100_000 ? 0 : 1)}k` : String(n));

/**
 * 상세 화면: 로그 이벤트 하나를 펼쳐 보는 것처럼 key/value 로 보여준다.
 * 줄 단위 배열을 돌려주고, 스크롤·스타일은 TUI 가 맡는다.
 */
/** 상세 화면에서 썸네일을 그릴 자리. `${THUMB_MARK}${첨부 번호}:${줄 번호}` 형태의 빈 줄로 넣고, TUI 가 그 자리에 이미지를 그린다 */
export const THUMB_MARK = '\u0000thumb:';

export function parseThumbMark(line: string): { index: number; row: number } | null {
  if (!line.startsWith(THUMB_MARK)) return null;
  const [index, row] = line.slice(THUMB_MARK.length).split(':').map(Number);
  return { index: index!, row: row! };
}

export interface DetailView {
  lines: string[];
  /** 고를 수 있는 트윗(답글, 그다음 in_reply_to)과 그 헤더 줄 위치. 화면에 나오는 순서 */
  /** 고를 수 있는 답글·상위 트윗. line 은 헤더 줄, end 는 블록이 끝난 다음 줄 */
  blocks: { tweet: Tweet; line: number; end: number }[];
}

/** detailView 의 줄만 */
export function detailLines(
  t: Tweet,
  width: number,
  replies: Tweet[] | 'loading' | 'failed',
  parents: Tweet[] = [],
  thumbRows = 0,
): string[] {
  return detailView(t, width, replies, parents, thumbRows).lines;
}

/** thumbRows > 0 이면 첨부마다 그만큼 썸네일 자리를 비워 둔다. 첨부 번호는 [본문 첨부…, 인용 트윗 첨부…] 순서 */
export function detailView(
  t: Tweet,
  width: number,
  replies: Tweet[] | 'loading' | 'failed',
  parents: Tweet[] = [],
  thumbRows = 0,
): DetailView {
  const blocks: DetailView['blocks'] = [];
  const kv = (k: string, v: string) => `${k.padEnd(12)}${v}`;
  const m = t.metrics;
  const metrics = [`replies=${count(m.replies)}`, `retweets=${count(m.retweets)}`, `quotes=${count(m.quotes)}`, `likes=${count(m.likes)}`];
  if (m.views !== undefined) metrics.push(`views=${count(m.views)}`);
  if (t.liked) metrics.push('liked=true');
  const out = [
    kv('event.id', t.id),
    kv('author', `@${t.author.screenName}${t.author.name ? ` (${cleanText(t.author.name)})` : ''}`),
    kv('timestamp', formatTimestamp(t.createdAt)),
    kv('url', tweetUrl(t)),
  ];
  if (t.retweetedBy) out.push(kv('via', `@${t.retweetedBy}`));
  if (t.replyTo) out.push(kv('reply_to', `@${t.replyTo}`));
  out.push(kv('metrics', metrics.join(' ')), '', 'message:');
  const bodyWidth = Math.max(MIN_BODY_WIDTH, width - INDENT.length);
  out.push(...wrap(cleanText(t.text) || '(empty)', bodyWidth).map((l) => INDENT + l));
  const mediaLines = (media: Tweet['media'], offset: number) =>
    media.flatMap((x, i) => [
      `${INDENT}[${offset + i + 1}] ${x.type}${x.width ? ` ${x.width}x${x.height}` : ''} ${x.type === 'photo' ? x.url : x.link}`,
      ...Array.from({ length: thumbRows }, (_, row) => `${THUMB_MARK}${offset + i}:${row}`),
    ]);
  if (t.media.length > 0) out.push('', 'attachments:', ...mediaLines(t.media, 0));
  if (t.quoted) {
    const q = t.quoted;
    out.push('', `quoted:     @${q.screenName}${q.name ? ` (${cleanText(q.name)})` : ''}`);
    out.push(...wrap(cleanText(q.text) || '(empty)', bodyWidth).map((l) => INDENT + l));
    if (q.media.length > 0) out.push(...mediaLines(q.media, t.media.length));
  }
  out.push('', 'replies:');
  if (replies === 'loading') out.push(`${INDENT}loading…`);
  else if (replies === 'failed') out.push(`${INDENT}failed to load`);
  else if (replies.length === 0) out.push(`${INDENT}(none)`);
  else
    for (const r of replies) {
      const b = tweetBlock(r, width - INDENT.length, 'reply');
      const line = out.length;
      out.push(`${INDENT}${b.prefix} ${b.who}${b.meta ? ' ' + b.meta : ''}`, ...[...b.body, ...b.quote].map((l) => INDENT + l));
      blocks.push({ tweet: r, line, end: out.length });
    }
  // 상위 대화는 본문·답글 흐름과 섞이지 않게 맨 아래에 따로 둔다
  if (parents.length > 0) {
    out.push('', 'in_reply_to:');
    for (const p of parents) {
      const b = tweetBlock(p, width - INDENT.length, 'parent');
      const line = out.length;
      out.push(`${INDENT}${b.prefix} ${b.who}${b.meta ? ' ' + b.meta : ''}`, ...[...b.body, ...b.quote].map((l) => INDENT + l));
      blocks.push({ tweet: p, line, end: out.length });
    }
  }
  return { lines: out, blocks };
}

export function renderSystem(message: string, o: Pick<RenderOptions, 'style'>, level = 'INFO '): string {
  return `${dim(formatTimestamp(new Date()), o as RenderOptions)} ${level} [bootstrap] ${message}`;
}
