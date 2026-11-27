// x.com 페이지의 MAIN world 에서 실행된다.
// 페이지가 스스로 보내는 요청은 건드리지 않고, 응답만 복사해서 content script 로 넘긴다.
import { matchOperation, PAGE_MESSAGE_SOURCE, type CapturePayload, type CapturedOperation } from '../../src/shared/protocol.ts';

function emit(operation: CapturedOperation, url: string, body: unknown): void {
  const payload: CapturePayload = { operation, url, capturedAt: Date.now(), body };
  window.postMessage({ source: PAGE_MESSAGE_SOURCE, payload }, window.location.origin);
}

// --- fetch ---
const originalFetch = window.fetch;
window.fetch = async function (this: unknown, input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const response = await originalFetch.call(this, input, init);
  try {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
    const op = matchOperation(url);
    if (op && response.ok) {
      response.clone().json().then((body) => emit(op, url, body), () => {});
    }
  } catch {
    // 가로채기 실패가 페이지 동작에 영향을 주면 안 된다
  }
  return response;
};

// --- XMLHttpRequest ---
const xhrUrls = new WeakMap<XMLHttpRequest, string>();
const originalOpen = XMLHttpRequest.prototype.open;
const originalSend = XMLHttpRequest.prototype.send;

XMLHttpRequest.prototype.open = function (this: XMLHttpRequest, ...args: unknown[]) {
  xhrUrls.set(this, String(args[1]));
  return (originalOpen as (...a: unknown[]) => void).apply(this, args);
} as typeof XMLHttpRequest.prototype.open;

XMLHttpRequest.prototype.send = function (this: XMLHttpRequest, body?: Document | XMLHttpRequestBodyInit | null) {
  const url = xhrUrls.get(this);
  const op = url ? matchOperation(url) : null;
  if (url && op) {
    this.addEventListener('load', () => {
      try {
        if (this.status < 200 || this.status >= 300) return;
        const data =
          this.responseType === 'json' ? this.response
          : this.responseType === '' || this.responseType === 'text' ? JSON.parse(this.responseText)
          : null;
        if (data) emit(op, url, data);
      } catch {
        // 무시
      }
    });
  }
  return originalSend.call(this, body);
};
