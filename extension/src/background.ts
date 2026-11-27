// 서비스 워커. 받은 응답을 로컬 브리지(tl)로 POST 한다.
// 브리지가 꺼져 있으면 조용히 버린다 — 브라우저 쪽 동작에는 아무 영향이 없다.
import { BRIDGE_HEADER, BRIDGE_HOST, BRIDGE_PORT, INGEST_PATH } from '../../src/shared/protocol.ts';

const ENDPOINT = `http://${BRIDGE_HOST}:${BRIDGE_PORT}${INGEST_PATH}`;

chrome.runtime.onMessage.addListener((message: { type?: string; payload?: unknown }) => {
  if (message?.type !== 'tl-capture') return;
  fetch(ENDPOINT, {
    method: 'POST',
    headers: { 'content-type': 'application/json', [BRIDGE_HEADER]: '1' },
    body: JSON.stringify(message.payload),
  }).catch(() => {});
});
