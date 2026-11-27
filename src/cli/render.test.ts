import { test } from 'node:test';
import assert from 'node:assert/strict';
import { cleanText, renderTweet } from './render.ts';
import { displayWidth, wrap } from './width.ts';
import type { Tweet } from './tweet.ts';

test('표시 폭: 한글·이모지 2칸, 영문 1칸', () => {
  assert.equal(displayWidth('abc'), 3);
  assert.equal(displayWidth('한글'), 4);
  assert.equal(displayWidth('ok😊'), 4);
  assert.equal(displayWidth('👍🏻'), 2); // 피부색 조합도 한 글자
});

test('줄바꿈: 폭을 넘지 않고, 원문 줄바꿈 유지, 긴 단어는 자른다', () => {
  const lines = wrap('가나다 라마바 사아자\n둘째줄 abcdefghijklmnop', 10);
  assert.ok(lines.every((l) => displayWidth(l) <= 10), JSON.stringify(lines));
  assert.deepEqual(lines, ['가나다', '라마바', '사아자', '둘째줄', 'abcdefghij', 'klmnop']);
  assert.deepEqual(wrap('a\n\nb', 10), ['a', '', 'b']);
});

test('장식용 유니코드 정리', () => {
  assert.equal(cleanText('𝐊𝐈 𝐒𝐄𝐎 ＮＥＷ'), 'KI SEO NEW');
  assert.equal(cleanText('a\n\n\n\nb  \n'), 'a\n\nb');
});

const tweet: Tweet = {
  id: '1',
  author: { screenName: 'alice', name: 'A' },
  text: '첫 줄\n둘째 줄은 조금 더 길어서 다음 줄로 넘어갑니다',
  createdAt: new Date(2026, 10, 27, 10, 38, 55, 924),
  mediaCount: 1,
  retweetedBy: 'bob',
  quoted: { screenName: 'q', text: '인용' },
};

test('여러 줄 렌더링: 헤더 + 들여쓴 본문', () => {
  const out = renderTweet(tweet, { style: false, width: 30, oneline: false }).split('\n');
  assert.equal(out[0], '2026-11-27 10:38:55.924 INFO  [feed-worker] @alice via=@bob media=1');
  assert.equal(out[1], '    첫 줄');
  assert.ok(out.slice(1).every((l) => l.startsWith('    ') && displayWidth(l) <= 30), JSON.stringify(out));
  assert.equal(out.at(-1), '    > @q: 인용');
});

test('한 줄 렌더링', () => {
  assert.equal(
    renderTweet(tweet, { style: false, width: 30, oneline: true }),
    '2026-11-27 10:38:55.924 INFO  [feed-worker] @alice via=@bob media=1: 첫 줄 ⏎ 둘째 줄은 조금 더 길어서 다음 줄로 넘어갑니다 quote=@q: 인용',
  );
});
