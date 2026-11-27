// 목록 검색 (/ 검색, n/N). 이미 불러온 트윗에서만 찾는다 — x.com 요청 없음.
import { cleanText } from './render.ts';
import type { Tweet } from './tweet.ts';

const fold = (s: string) => cleanText(s).toLowerCase();

/** 본문·작성자(@아이디, 이름)·인용 트윗에서 대소문자 구분 없이 찾는다 */
export function matches(t: Tweet, query: string): boolean {
  const q = fold(query);
  if (!q) return false;
  const fields = [t.text, `@${t.author.screenName}`, t.author.name, t.retweetedBy ? `@${t.retweetedBy}` : ''];
  if (t.quoted) fields.push(t.quoted.text, `@${t.quoted.screenName}`, t.quoted.name);
  return fields.some((f) => fold(f).includes(q));
}

export interface Hit {
  index: number;
  /** 끝에서 처음으로(또는 반대로) 넘어갔는지 */
  wrapped: boolean;
}

/**
 * from 위치부터 dir 방향으로 다음 일치를 찾는다. 끝까지 없으면 반대쪽 끝에서 이어서 찾는다.
 * inclusive 면 from 자신도 후보로 본다 (새 검색은 지금 위치부터, n/N 은 다음 것부터).
 */
export function findMatch(tweets: Tweet[], query: string, from: number, dir: 1 | -1, inclusive = false): Hit | null {
  const n = tweets.length;
  if (n === 0 || !fold(query)) return null;
  for (let step = inclusive ? 0 : 1; step <= n; step++) {
    const raw = from + dir * step;
    const index = ((raw % n) + n) % n;
    if (matches(tweets[index]!, query)) return { index, wrapped: raw < 0 || raw >= n };
  }
  return null;
}

/** 일치하는 트윗 수와, index 가 그중 몇 번째인지 (1부터) */
export function matchPosition(tweets: Tweet[], query: string, index: number): { nth: number; total: number } {
  let nth = 0;
  let total = 0;
  tweets.forEach((t, i) => {
    if (!matches(t, query)) return;
    total++;
    if (i <= index) nth = total;
  });
  return { nth, total };
}

/** 한 줄 안에서 일치하는 부분을 mark 로 감싼다 (대소문자 구분 없음). 줄바꿈에 걸친 일치는 표시하지 않는다 */
export function highlight(line: string, query: string, mark: (s: string) => string): string {
  const q = query.toLowerCase();
  if (!q) return line;
  const lower = line.toLowerCase();
  // toLowerCase 가 길이를 바꾸는 문자(예: İ)가 있으면 위치가 어긋나므로 표시하지 않는다
  if (lower.length !== line.length) return line;
  let out = '';
  let i = 0;
  for (let at = lower.indexOf(q); at !== -1; at = lower.indexOf(q, i)) {
    out += line.slice(i, at) + mark(line.slice(at, at + q.length));
    i = at + q.length;
  }
  return out + line.slice(i);
}
