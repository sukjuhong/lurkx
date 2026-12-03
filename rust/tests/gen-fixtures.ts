// TS 버전(../src) 파서 결과를 Rust 테스트(golden.rs)의 기댓값으로 저장한다.
// 입력은 데모 데이터(합성)라서 커밋해도 된다. 실제 응답(.dump/)은 여기에 넣지 않는다.
//   node rust/tests/gen-fixtures.ts
import { writeFileSync } from 'node:fs';
import { DemoData, detailBody, homeBody, profileBody } from '../../src/cli/demo.ts';
import { parseConversation, parseTimeline } from '../../src/cli/parse.ts';
import type { Tweet } from '../../src/cli/tweet.ts';

const NOW = Date.UTC(2026, 10, 27, 12, 0, 0);
// Date 는 ms 로, undefined 필드는 빼서 Rust 쪽 직렬화와 같은 모양으로
const plain = (t: Tweet | null) => (t ? JSON.parse(JSON.stringify({ ...t, createdAt: t.createdAt.getTime() })) : null);

const cases: { name: string; body: unknown; focal?: string; expected: unknown }[] = [];
for (const seed of [1, 2, 3]) {
  const data = new DemoData(seed, () => NOW);
  for (const page of [1, 2]) {
    const body = homeBody(data.page('for-you'));
    cases.push({ name: `home seed=${seed} page=${page}`, body, expected: parseTimeline(body).map(plain) });
  }
  const tweets = parseTimeline(cases.at(-1)!.body);
  for (const t of tweets.slice(0, 3)) {
    const body = detailBody(data.conversation(t.id));
    const c = parseConversation(body, t.id);
    cases.push({
      name: `detail seed=${seed} ${t.id}`,
      body,
      focal: t.id,
      expected: { focal: plain(c.focal), parents: c.parents.map(plain), replies: c.replies.map(plain) },
    });
  }
  const author = data.user(tweets[0]!.author.screenName);
  const body = profileBody(data.page('profile', 10, author));
  cases.push({ name: `profile seed=${seed}`, body, expected: parseTimeline(body).map(plain) });
}

const file = new URL('./fixtures/demo.json', import.meta.url);
writeFileSync(file, JSON.stringify(cases) + '\n');
console.log(`${cases.length} cases → ${file.pathname}`);
