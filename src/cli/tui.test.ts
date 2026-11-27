import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fitCells, imageUrl } from './image.ts';
import { parseKeys } from './keys.ts';
import { Timeline } from './store.ts';
import type { Tweet } from './tweet.ts';

test('키 나누기: 방향키·Esc·마우스 휠·여러 키 한꺼번에', () => {
  assert.deepEqual(parseKeys('jk'), ['j', 'k']);
  assert.deepEqual(parseKeys('\x1b[A\x1b[B\x1bOC'), ['up', 'down', 'right']);
  assert.deepEqual(parseKeys('\x1b'), ['esc']);
  assert.deepEqual(parseKeys('\x1b[<65;10;5M\x1b[<64;10;5M'), ['wheeldown', 'wheelup']);
  assert.deepEqual(parseKeys('\r\x03\x04\x15 '), ['enter', 'ctrl-c', 'ctrl-d', 'ctrl-u', 'space']);
});

const t = (id: string, minutes: number, retweetedBy?: string): Tweet => ({
  id,
  author: { screenName: 'a', name: 'A' },
  text: id,
  createdAt: new Date(2026, 10, 27, 10, minutes),
  mediaCount: 0,
  media: [],
  metrics: { replies: 0, retweets: 0, quotes: 0, likes: 0, bookmarks: 0 },
  liked: false,
  retweetedBy,
});

test('타임라인: 최신이 위, 중복 제외, 새 트윗이 위에 들어와도 선택은 같은 트윗', () => {
  const tl = new Timeline();
  assert.equal(tl.add([t('1', 1), t('3', 3), t('2', 2)]), 3);
  assert.deepEqual(tl.tweets.map((x) => x.id), ['3', '2', '1']);
  tl.move(1);
  assert.equal(tl.current?.id, '2');
  assert.equal(tl.add([t('2', 2), t('5', 5), t('4', 4)]), 2); // 새로고침으로 최신 트윗이 위에 추가
  assert.equal(tl.current?.id, '2');
  assert.equal(tl.add([t('2', 2, 'bob')]), 1); // 같은 트윗의 리트윗은 따로
  tl.move(100);
  assert.ok(tl.atEnd);
  tl.move(-100);
  assert.equal(tl.selected, 0);
});

test('이미지: 비율 유지하며 칸에 맞추기, CDN 형식 파라미터', () => {
  assert.deepEqual(fitCells(800, 400, 100, 50), { cols: 100, rows: 25 });
  assert.deepEqual(fitCells(400, 800, 100, 50), { cols: 50, rows: 50 }); // 칸은 세로가 가로의 2배
  assert.deepEqual(fitCells(undefined, undefined, 80, 20), { cols: 80, rows: 20 });
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/media/AbC.jpg' }, 'kitty'), 'https://pbs.twimg.com/media/AbC?format=png&name=medium');
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/media/AbC.jpg' }, 'iterm'), 'https://pbs.twimg.com/media/AbC?format=jpg&name=medium');
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/amplify_video_thumb/1/img/x.jpg' }, 'iterm', '240x240'), 'https://pbs.twimg.com/amplify_video_thumb/1/img/x?format=jpg&name=240x240');
  assert.deepEqual(fitCells(720, 1280, 24, 8), { cols: 9, rows: 8 }); // 세로 동영상 썸네일
});
