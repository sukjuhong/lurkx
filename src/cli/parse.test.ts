// 합성 fixture: 실제 x.com 응답의 모양만 흉내 낸 것. 실제 응답과 다르면 --dump 로 받은 파일을 보고 맞춘다.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseConversation, parseTimeline } from './parse.ts';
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
  assert.deepEqual(t.quoted, { id: '0', screenName: 'q', name: 'Q', text: 'quoted text', media: [] });

  const note = { ...tweet('2', 'a', 'short…'), note_tweet: { note_tweet_results: { result: { text: 'long\nlong', entity_set: {} } } } };
  const [n] = parseTimeline(body([entry('tweet-2', note)]));
  assert.equal(n.text, 'long\nlong');
  assert.match(renderTweet(n, { style: false, width: 80, oneline: true }), /INFO {2}\[feed-worker\] @a: long ⏎ long$/);
});

test('미디어·지표·좋아요 여부, 트윗 상세(TweetDetail) 응답', () => {
  const r = {
    ...tweet('5', 'a', 'pic', {
      favorite_count: 12, retweet_count: 3, reply_count: 2, quote_count: 1, bookmark_count: 0, favorited: true,
      in_reply_to_screen_name: 'b',
      extended_entities: { media: [
        { type: 'photo', media_url_https: 'https://pbs.twimg.com/media/p.jpg', expanded_url: 'https://x.com/a/status/5/photo/1', original_info: { width: 800, height: 600 } },
        { type: 'video', media_url_https: 'https://pbs.twimg.com/thumb.jpg', expanded_url: 'https://x.com/a/status/5/video/1' },
      ] },
    }),
    views: { count: '555' },
  };
  const detail = { data: { threaded_conversation_with_injections_v2: { instructions: [{ entries: [entry('tweet-5', r)] }] } } };
  const [t] = parseTimeline(detail);
  assert.deepEqual(t.metrics, { replies: 2, retweets: 3, quotes: 1, likes: 12, bookmarks: 0, views: 555 });
  assert.equal(t.liked, true);
  assert.equal(t.replyTo, 'b');
  assert.deepEqual(t.media.map((m) => [m.type, m.url, m.width]), [
    ['photo', 'https://pbs.twimg.com/media/p.jpg', 800],
    ['video', 'https://pbs.twimg.com/thumb.jpg', undefined],
  ]);
});

test('트윗 상세: 상위 트윗 / 이 트윗 / 답글만, 관련 트윗 추천은 제외', () => {
  const conv = (id: string, screen: string, conversation: string) => tweet(id, screen, id, { conversation_id_str: conversation });
  const module = (entryId: string, results: unknown[]) => ({
    entryId,
    content: { items: results.map((result) => ({ item: { itemContent: { tweet_results: { result } } } })) },
  });
  const detail = { data: { threaded_conversation_with_injections_v2: { instructions: [{ type: 'TimelineAddEntries', entries: [
    entry('tweet-10', conv('10', 'root', '10')),
    entry('tweet-11', conv('11', 'me', '10')),
    module('conversationthread-12', [conv('12', 'r1', '10'), conv('13', 'me', '10')]),
    module('tweetdetailrelatedtweets-99', [conv('98', 'other', '98')]),
    // 엔트리 이름이 같아도 다른 대화면 제외
    module('conversationthread-97', [conv('97', 'other', '96')]),
    { entryId: 'cursor-bottom-1', content: { value: 'x' } },
  ] }] } } };
  const c = parseConversation(detail, '11');
  assert.equal(c.focal?.id, '11');
  assert.deepEqual(c.parents.map((t) => t.id), ['10']);
  assert.deepEqual(c.replies.map((t) => t.id), ['12', '13']);
  assert.deepEqual(parseConversation(detail, 'missing').focal, null);
});

test('프로필 글 목록(UserTweets): timeline_v2 / timeline 두 모양, 고정 트윗(TimelinePinEntry)', () => {
  const instructions = [
    { type: 'TimelinePinEntry', entry: entry('tweet-1', tweet('1', 'me', 'pinned')) },
    { type: 'TimelineAddEntries', entries: [
      entry('tweet-2', tweet('2', 'me', 'two')),
      { entryId: 'who-to-follow-1', content: { items: [{ item: { itemContent: { user_results: {} } } }] } },
      { entryId: 'cursor-bottom-1', content: { value: 'x' } },
    ] },
  ];
  for (const key of ['timeline_v2', 'timeline']) {
    const body = { data: { user: { result: { [key]: { timeline: { instructions } } } } } };
    assert.deepEqual(parseTimeline(body).map((t) => t.text), ['pinned', 'two'], key);
  }
});

test('모르는 모양은 throw 없이 빈 배열', () => {
  assert.deepEqual(parseTimeline(null), []);
  assert.deepEqual(parseTimeline({ data: {} }), []);
  assert.deepEqual(parseTimeline(body([{ entryId: 'cursor-top', content: { value: 'x' } }])), []);
});
