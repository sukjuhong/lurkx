// 합성 fixture: 실제 x.com 응답의 모양만 흉내 낸 것. 실제 응답과 다르면 --dump 로 받은 파일을 보고 맞춘다.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseTimeline } from './parse.ts';
import { renderTweet } from './render.ts';

const user = (screen_name: string, useCore = true) => ({
  result: useCore ? { core: { screen_name, name: screen_name.toUpperCase() } } : { legacy: { screen_name, name: 'L' } },
});

const tweet = (id: string, screen: string, full_text: string, extra: Record<string, unknown> = {}) => ({
  __typename: 'Tweet',
  rest_id: id,
  core: { user_results: user(screen) },
  legacy: { id_str: id, full_text, created_at: 'Fri Nov 27 01:00:00 +0000 2026', entities: {}, ...extra },
});

const entry = (entryId: string, result: unknown, itemExtra: Record<string, unknown> = {}) => ({
  entryId,
  content: { itemContent: { tweet_results: { result }, ...itemExtra } },
});

const body = (entries: unknown[]) => ({
  data: { home: { home_timeline_urt: { instructions: [{ type: 'TimelineAddEntries', entries }] } } },
});

test('일반 트윗: 작성자·본문·snowflake 시각', () => {
  const [t] = parseTimeline(body([entry('tweet-1', tweet('1861234567890123456', 'alice', 'hello'))]));
  assert.equal(t.author.screenName, 'alice');
  assert.equal(t.text, 'hello');
  assert.equal(t.createdAt.getTime(), Number((1861234567890123456n >> 22n) + 1288834974657n));
});

test('예전 구조(legacy.screen_name)도 읽는다', () => {
  const r = { ...tweet('1', 'x', 'hi'), core: { user_results: user('bob', false) } };
  assert.equal(parseTimeline(body([entry('tweet-1', r)]))[0].author.screenName, 'bob');
});

test('광고는 제외한다', () => {
  const tweets = parseTimeline(body([
    entry('promoted-tweet-1', tweet('1', 'ad', 'buy')),
    entry('tweet-2', tweet('2', 'ad2', 'buy'), { promotedMetadata: {} }),
    entry('tweet-3', tweet('3', 'ok', 'real')),
  ]));
  assert.deepEqual(tweets.map((t) => t.author.screenName), ['ok']);
});

test('리트윗은 원본 작성자 + via', () => {
  const rt = tweet('10', 'carol', 'RT @dave: orig', { retweeted_status_result: { result: tweet('9', 'dave', 'orig') } });
  const [t] = parseTimeline(body([entry('tweet-10', rt)]));
  assert.equal(t.author.screenName, 'dave');
  assert.equal(t.retweetedBy, 'carol');
  assert.equal(t.text, 'orig');
});

test('TweetWithVisibilityResults 래퍼, 대화 묶음(module)', () => {
  const tweets = parseTimeline(body([
    { entryId: 'home-conversation-1', content: { items: [
      { item: { itemContent: { tweet_results: { result: { __typename: 'TweetWithVisibilityResults', tweet: tweet('1', 'a', 'one') } } } } },
      { item: { itemContent: { tweet_results: { result: tweet('2', 'b', 'two') } } } },
    ] } },
  ]));
  assert.deepEqual(tweets.map((t) => t.text), ['one', 'two']);
});

test('링크 펼치기, 이미지 링크 제거, HTML 엔티티, 긴 트윗, 인용', () => {
  const r = {
    ...tweet('1', 'a', 'a &amp; b https://t.co/u https://t.co/m', {
      entities: { urls: [{ url: 'https://t.co/u', expanded_url: 'https://example.com' }], media: [{ url: 'https://t.co/m' }] },
      extended_entities: { media: [{}, {}] },
    }),
    quoted_status_result: { result: tweet('0', 'q', 'quoted text') },
  };
  const [t] = parseTimeline(body([entry('tweet-1', r)]));
  assert.equal(t.text, 'a & b https://example.com');
  assert.equal(t.mediaCount, 2);
  assert.deepEqual(t.quoted, { screenName: 'q', text: 'quoted text' });

  const note = { ...tweet('2', 'a', 'short…'), note_tweet: { note_tweet_results: { result: { text: 'long\nlong', entity_set: {} } } } };
  const [n] = parseTimeline(body([entry('tweet-2', note)]));
  assert.equal(n.text, 'long\nlong');
  assert.match(renderTweet(n, { style: false, width: 80, oneline: true }), /INFO {2}\[feed-worker\] @a: long ⏎ long$/);
});

test('모르는 모양은 throw 없이 빈 배열', () => {
  assert.deepEqual(parseTimeline(null), []);
  assert.deepEqual(parseTimeline({ data: {} }), []);
  assert.deepEqual(parseTimeline(body([{ entryId: 'cursor-top', content: { value: 'x' } }])), []);
});
