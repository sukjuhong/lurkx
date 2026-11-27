import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fakeLogLine } from './boss.ts';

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
