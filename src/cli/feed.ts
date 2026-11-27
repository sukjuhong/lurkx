// 받은 타임라인 응답을 파싱·중복 제거해서 로그 줄로 출력한다. 데이터를 어디서 받든(숨은 브라우저 / 확장) 공통.
import { mkdirSync, writeFileSync } from 'node:fs';
import type { CapturePayload } from '../shared/protocol.ts';
import type { Screen } from './boss.ts';
import { parseTimeline } from './parse.ts';
import { renderSystem, renderTweet } from './render.ts';

export interface Feed {
  /** 새로 출력한 트윗 수를 돌려준다 */
  ingest(payload: CapturePayload): number;
  system(message: string, level?: 'INFO ' | 'WARN ' | 'ERROR'): void;
}

export function createFeed(options: { dump: boolean; oneline: boolean }, screen: Pick<Screen, 'print'>): Feed {
  const style = process.stdout.isTTY === true;
  const seen = new Set<string>();
  // 터미널 크기를 바꿀 수 있으니 출력할 때마다 폭을 다시 읽는다
  const renderOptions = () => ({ style, oneline: options.oneline, width: process.stdout.columns ?? 100 });

  return {
    ingest(payload) {
      if (options.dump) {
        // 타임라인·계정 정보가 들어 있다. 커밋 금지(.gitignore 처리됨)
        mkdirSync('.dump', { recursive: true });
        writeFileSync(`.dump/${payload.capturedAt}-${payload.operation}.json`, JSON.stringify(payload.body, null, 2));
      }
      const fresh = parseTimeline(payload.body)
        .filter((t) => {
          const key = `${t.id}:${t.retweetedBy ?? ''}`;
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        })
        .sort((a, b) => a.createdAt.getTime() - b.createdAt.getTime()); // 로그처럼 오래된 것 → 최신
      const opts = renderOptions();
      for (const t of fresh) screen.print(renderTweet(t, opts));
      return fresh.length;
    },
    system(message, level = 'INFO ') {
      screen.print(renderSystem(message, { style }, level));
    },
  };
}
