// 개발 모드(--demo)의 합성 데이터가 실제 파서로 그대로 읽히는지
import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { CapturePayload } from '../shared/protocol.ts';
import { DemoData, demoWatcher, detailBody, homeBody, profileBody } from './demo.ts';
import { parseConversation, parseTimeline } from './parse.ts';

const NOW = Date.UTC(2026, 10, 30, 3, 0, 0);

test('데모 타임라인: 파서로 읽히고, 시각은 지금보다 과거로 내려가며, 더 불러오면 더 과거', () => {
  const data = new DemoData(1, () => NOW);
  const first = parseTimeline(homeBody(data.page('for-you')));
  assert.equal(first.length, 20);
  // 리트윗은 원글 시각이라 빼고 본다 (목록은 어차피 시각순으로 다시 정렬한다)
  const own = (ts: typeof first) => ts.filter((t) => !t.retweetedBy).map((t) => t.createdAt.getTime());
  const times = own(first);
  assert.ok(first.every((t) => t.createdAt.getTime() < NOW));
  assert.deepEqual(times, [...times].sort((a, b) => b - a));
  const older = parseTimeline(homeBody(data.page('for-you')));
  assert.ok(own(older)[0]! < times.at(-1)!);
  // 리트윗·인용·답글이 섞여 있다
  const all = [...first, ...older];
  assert.ok(all.some((t) => t.retweetedBy));
  assert.ok(all.some((t) => t.quoted));
  assert.ok(all.some((t) => t.replyTo));
});

test('데모 타임라인: 시드가 같으면 같은 트윗', () => {
  const a = parseTimeline(homeBody(new DemoData(7, () => NOW).page('x'))).map((t) => t.text);
  const b = parseTimeline(homeBody(new DemoData(7, () => NOW).page('x'))).map((t) => t.text);
  assert.deepEqual(a, b);
});

test('데모 상세: 답글은 같은 대화, 답글인 트윗은 원글이 in_reply_to 로', () => {
  const data = new DemoData(3, () => NOW);
  const tweets = parseTimeline(homeBody(data.page('for-you')));
  for (const t of tweets) {
    const c = parseConversation(detailBody(data.conversation(t.id)), t.id);
    assert.equal(c.focal?.id, t.id);
    for (const r of c.replies) {
      assert.equal(r.replyTo, c.focal!.author.screenName);
      assert.notEqual(r.author.screenName, r.replyTo); // 자기 글에 자기 답글 없음
    }
    const times = c.replies.map((r) => r.createdAt.getTime());
    assert.deepEqual(times, [...times].sort((a, b) => a - b));
    assert.ok(times.every((ms) => ms >= c.focal!.createdAt.getTime() && ms <= NOW));
    if (t.replyTo && !t.retweetedBy) assert.equal(c.parents[0]?.author.screenName, t.replyTo);
  }
});

test('데모 사람별 글: 그 사람 글(또는 그 사람이 리트윗한 글)만, 없는 사람은 0', async () => {
  const got: { name: string; body: unknown }[] = [];
  const sink = { ingest: (_: CapturePayload) => 0, system() {}, profile: (name: string, body: unknown) => (got.push({ name, body }), 1) };
  const w = demoWatcher(sink, { delayMs: 0 });
  assert.equal(await w.profile('alice'), 1);
  const tweets = parseTimeline(got[0]!.body);
  assert.ok(tweets.length > 0);
  assert.ok(tweets.every((t) => t.author.screenName === 'alice' || t.retweetedBy === 'alice'));
  assert.equal(await w.profile('nobody_here'), 0);
  assert.equal(parseTimeline(profileBody([])).length, 0);
  await w.close();
});

test('데모 Watcher: 첫 페이지가 오고, 더 불러오기는 끝이 있고, 팔로잉 탭은 처음만 응답', async () => {
  const payloads: CapturePayload[] = [];
  const sink = { ingest: (p: CapturePayload) => (payloads.push(p), parseTimeline(p.body).length), system() {} };
  const w = demoWatcher(sink, { delayMs: 0 });
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(payloads[0]?.operation, 'HomeTimeline');
  let pages = 1;
  while ((await w.more()).pages > 0) pages++;
  assert.equal(pages, 6);
  assert.equal(await w.switchTab('following'), 1);
  assert.equal(payloads.at(-1)?.operation, 'HomeLatestTimeline');
  await w.switchTab('for-you');
  assert.equal(await w.switchTab('following'), 0);
  await w.close();
});
