import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createScreen, fakeLogLine } from './boss.ts';

test('가짜 로그 줄: 트윗과 같은 타임스탬프 형식의 서버 로그', () => {
  const now = new Date(2026, 10, 27, 10, 31, 2, 114);
  let seed = 1;
  const rng = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  for (let i = 0; i < 200; i++) {
    const line = fakeLogLine(rng, now);
    assert.match(line, /^2026-11-27 10:31:02\.114 (INFO |DEBUG|WARN ) \[(http-worker-\d|scheduler)\] /);
    assert.ok(!line.includes('{id}') && !line.includes('@'), line);
  }
});

function fakeStream() {
  const writes: string[] = [];
  return { writes, stream: { columns: 80, write: (s: string) => (writes.push(s), true) } as unknown as NodeJS.WriteStream };
}

test('보스 모드: 대체 화면으로 전환하고, 그동안 온 출력은 돌아올 때 내보낸다', () => {
  const { writes, stream } = fakeStream();
  const screen = createScreen(stream);
  screen.print('tweet-1');
  assert.deepEqual(writes, ['tweet-1\n']);

  screen.toggleBoss();
  assert.equal(screen.boss, true);
  assert.ok(writes[1]!.startsWith('\x1b[?1049h'));
  screen.print('tweet-2');
  assert.ok(!writes.join('').includes('tweet-2'));
  assert.ok(writes.slice(2).every((w) => w.length <= 81), '가짜 로그는 터미널 폭으로 자른다');

  screen.toggleBoss();
  assert.equal(screen.boss, false);
  assert.deepEqual(writes.slice(-2), ['\x1b[?1049l', 'tweet-2\n']);
});

test('restore: 보스 모드에서 종료해도 원래 화면으로 돌아온다', () => {
  const { writes, stream } = fakeStream();
  const screen = createScreen(stream);
  screen.restore();
  assert.deepEqual(writes, []);
  screen.toggleBoss();
  screen.restore();
  assert.equal(screen.boss, false);
  assert.equal(writes.at(-1), '\x1b[?1049l');
});
