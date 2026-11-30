import { test } from 'node:test';
import assert from 'node:assert/strict';
import { cleanText, detailLines, detailView, parseThumbMark, renderTweet } from './render.ts';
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
  assert.equal(cleanText('ㅋㅋㅋ ㅠㅠ ＡＢ'), 'ㅋㅋㅋ ㅠㅠ AB'); // 한글 자모는 그대로
});

const tweet: Tweet = {
  id: '1',
  author: { screenName: 'alice', name: 'A' },
  text: '첫 줄\n둘째 줄은 조금 더 길어서 다음 줄로 넘어갑니다',
  createdAt: new Date(2026, 10, 27, 10, 38, 55, 924),
  mediaCount: 1,
  media: [{ type: 'photo', url: 'https://pbs.twimg.com/media/abc.jpg', link: 'https://x.com/alice/status/1/photo/1', width: 800, height: 600 }],
  metrics: { replies: 2, retweets: 0, quotes: 0, likes: 12_345, bookmarks: 0, views: 555 },
  liked: true,
  retweetedBy: 'bob',
  quoted: { id: '2', screenName: 'q', name: 'Q', text: '인용', media: [] },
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

test('상세 화면: key/value + 본문 + 첨부 + 답글', () => {
  const reply: Tweet = { ...tweet, id: '3', text: '답글', retweetedBy: undefined, replyTo: 'alice', quoted: undefined, mediaCount: 0, media: [] };
  const out = detailLines(tweet, 40, [reply]);
  assert.ok(out.includes('author      @alice (A)'), out.join('\n'));
  assert.ok(out.includes('url         https://x.com/alice/status/1'));
  assert.ok(out.includes('metrics     replies=2 retweets=0 quotes=0 likes=12.3k views=555 liked=true'));
  assert.ok(out.includes('    [1] photo 800x600 https://pbs.twimg.com/media/abc.jpg'));
  assert.ok(out.at(-1)!.endsWith('답글'));
  assert.deepEqual(detailLines(tweet, 40, 'loading').slice(-2), ['replies:', '    loading…']);
});

test('상세 화면 썸네일 자리: 첨부마다 thumbRows 줄, 인용 트윗 첨부는 번호가 이어진다', () => {
  const withQuotedMedia: Tweet = { ...tweet, quoted: { ...tweet.quoted!, media: [tweet.media[0]!] } };
  const marks = detailLines(withQuotedMedia, 60, [], [], 2).map(parseThumbMark).filter((m) => m !== null);
  assert.deepEqual(marks, [{ index: 0, row: 0 }, { index: 0, row: 1 }, { index: 1, row: 0 }, { index: 1, row: 1 }]);
  assert.equal(detailLines(tweet, 60, []).some((l) => parseThumbMark(l)), false);
});

test('상세 화면 섹션 순서: 본문 → 답글 → 상위 대화(in_reply_to)는 맨 아래', () => {
  const parent: Tweet = { ...tweet, id: '0', text: '상위', retweetedBy: undefined, quoted: undefined };
  const reply: Tweet = { ...tweet, id: '3', text: '답글', retweetedBy: undefined, quoted: undefined };
  const out = detailLines(tweet, 60, [reply], [parent]);
  const at = (s: string) => out.indexOf(s);
  assert.ok(at('message:') < at('replies:') && at('replies:') < at('in_reply_to:'), out.join('\n'));
  assert.ok(out.at(-1)!.endsWith('상위'));
});

test('상세 화면에서 고를 수 있는 트윗: 답글 다음 in_reply_to, 헤더 줄 위치', () => {
  const parent: Tweet = { ...tweet, id: '0', text: '상위', retweetedBy: undefined, quoted: undefined };
  const r1: Tweet = { ...tweet, id: '3', text: '답글1', retweetedBy: undefined, quoted: undefined };
  const r2: Tweet = { ...tweet, id: '4', text: '답글2', retweetedBy: undefined, quoted: undefined };
  const view = detailView(tweet, 60, [r1, r2], [parent]);
  assert.deepEqual(view.blocks.map((b) => b.tweet.id), ['3', '4', '0']);
  for (const b of view.blocks) assert.match(view.lines[b.line]!, /INFO {2}\[(reply|parent)\] @alice/);
  // 블록은 헤더부터 본문 끝까지, 서로 겹치지 않고, 빈 줄을 넘지 않는다 (클릭한 줄 → 트윗)
  for (const [i, b] of view.blocks.entries()) {
    assert.ok(b.end > b.line);
    assert.ok(view.lines.slice(b.line, b.end).every((l) => l.trim() !== ''));
    const next = view.blocks[i + 1];
    if (next) assert.ok(b.end <= next.line);
  }
  assert.deepEqual(detailView(tweet, 60, 'loading').blocks, []);
});
