// ISOLATED world. MAIN world(inject)가 보낸 메시지를 background 로 전달만 한다.
// (x.com 의 CSP 와 무관하게 localhost 로 보내기 위해 실제 전송은 background 가 맡는다)
import { PAGE_MESSAGE_SOURCE } from '../../src/shared/protocol.ts';

window.addEventListener('message', (event: MessageEvent) => {
  if (event.source !== window) return;
  const data = event.data as { source?: string; payload?: unknown } | null;
  if (data?.source !== PAGE_MESSAGE_SOURCE || !data.payload) return;
  chrome.runtime.sendMessage({ type: 'tl-capture', payload: data.payload }).catch(() => {
    // 확장이 다시 로드된 직후 등에는 실패할 수 있다
  });
});
