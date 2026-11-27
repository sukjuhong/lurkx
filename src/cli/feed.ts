// 스트림 출력: 받은 타임라인 응답을 파싱·중복 제거해서 로그 줄로 흘려 쓴다.
// 키 입력을 받지 않는 경우(확장 모드 --bridge, 파이프로 출력할 때)에 쓴다. 터미널에서는 tui.ts 가 화면을 그린다.
import { mkdirSync, writeFileSync } from 'node:fs';
import type { CapturePayload } from '../shared/protocol.ts';
import { parseTimeline } from './parse.ts';
import { renderSystem, renderTweet } from './render.ts';

export interface Feed {
  /** 새로 출력한 트윗 수를 돌려준다 */
  ingest(payload: CapturePayload): number;
  system(message: string, level?: 'INFO ' | 'WARN ' | 'ERROR'): void;
}

/** --dump: 원본 응답 저장. 타임라인·계정 정보가 들어 있다. 커밋 금지(.gitignore 처리됨) */
export function dumpPayload(payload: { capturedAt: number; operation: string; body: unknown }): void {
  mkdirSync('.dump', { recursive: true });
  writeFileSync(`.dump/${payload.capturedAt}-${payload.operation}.json`, JSON.stringify(payload.body, null, 2));
}

export function createFeed(options: { dump: boolean; oneline: boolean }): Feed {
  const style = process.stdout.isTTY === true;
  const seen = new Set<string>();
  // 터미널 크기를 바꿀 수 있으니 출력할 때마다 폭을 다시 읽는다
  const renderOptions = () => ({ style, oneline: options.oneline, width: process.stdout.columns ?? 100 });

  return {
    ingest(payload) {
      if (options.dump) dumpPayload(payload);
      const fresh = parseTimeline(payload.body)
        .filter((t) => {
          const key = `${t.id}:${t.retweetedBy ?? ''}`;
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        })
        .sort((a, b) => a.createdAt.getTime() - b.createdAt.getTime()); // 로그처럼 오래된 것 → 최신
      const opts = renderOptions();
      for (const t of fresh) console.log(renderTweet(t, opts));
      return fresh.length;
    },
    system(message, level = 'INFO ') {
      console.log(renderSystem(message, { style }, level));
    },
  };
}
