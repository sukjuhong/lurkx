// 확장 프로그램과 로컬 브리지(tl)가 함께 쓰는 약속.

export const BRIDGE_HOST = '127.0.0.1';
export const BRIDGE_PORT = 7878;
export const INGEST_PATH = '/ingest';

// 일반 웹 페이지가 localhost 로 가짜 데이터를 POST 하지 못하게 하는 커스텀 헤더.
// 웹 페이지에서 이 헤더를 붙이면 CORS preflight 가 필요해지는데, 브리지는 preflight 에 응답하지 않는다.
export const BRIDGE_HEADER = 'x-tl-bridge';

// 가로챌 GraphQL 오퍼레이션. 지금은 홈 타임라인(추천 / 팔로잉)만.
export const CAPTURED_OPERATIONS = ['HomeTimeline', 'HomeLatestTimeline'] as const;
export type CapturedOperation = (typeof CAPTURED_OPERATIONS)[number];

export interface CapturePayload {
  operation: CapturedOperation;
  url: string;
  capturedAt: number;
  body: unknown;
}

// inject(MAIN world) → content(ISOLATED world) 로 넘길 때 쓰는 window.postMessage 표식
export const PAGE_MESSAGE_SOURCE = 'tl-inject';

/** x.com GraphQL 요청 URL 의 오퍼레이션 이름 (HomeTimeline, TweetDetail 등) */
export function operationName(url: string): string | null {
  return /\/i\/api\/graphql\/[^/]+\/([A-Za-z]+)/.exec(url)?.[1] ?? null;
}

export function matchOperation(url: string): CapturedOperation | null {
  const op = operationName(url) as CapturedOperation | null;
  return op && CAPTURED_OPERATIONS.includes(op) ? op : null;
}
