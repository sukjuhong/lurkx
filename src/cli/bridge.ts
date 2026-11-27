// 확장 모드: Chrome 확장이 POST 하는 응답을 받는 로컬 서버
import { createServer } from 'node:http';
import { BRIDGE_HEADER, BRIDGE_HOST, BRIDGE_PORT, INGEST_PATH, type CapturePayload } from '../shared/protocol.ts';
import type { Feed } from './feed.ts';

const MAX_BODY_BYTES = 20 * 1024 * 1024;

export function startBridge(feed: Feed): void {
  const server = createServer((req, res) => {
    // 확장에서 오는 요청만 받는다. preflight(OPTIONS)에는 응답하지 않으므로 일반 웹 페이지는 이 헤더를 붙일 수 없다.
    if (req.method !== 'POST' || req.url !== INGEST_PATH || req.headers[BRIDGE_HEADER] !== '1') {
      res.writeHead(404).end();
      return;
    }
    const chunks: Buffer[] = [];
    let size = 0;
    req.on('data', (c: Buffer) => {
      size += c.length;
      if (size > MAX_BODY_BYTES) {
        res.writeHead(413).end();
        req.destroy();
        return;
      }
      chunks.push(c);
    });
    req.on('end', () => {
      if (res.writableEnded) return;
      res.writeHead(204).end();
      try {
        feed.ingest(JSON.parse(Buffer.concat(chunks).toString('utf8')) as CapturePayload);
      } catch (e) {
        feed.system(`payload rejected: ${(e as Error).message}`, 'WARN ');
      }
    });
  });

  server.on('error', (e: NodeJS.ErrnoException) => {
    feed.system(e.code === 'EADDRINUSE' ? `port ${BRIDGE_PORT} already in use` : e.message, 'ERROR');
    process.exit(1);
  });

  server.listen(BRIDGE_PORT, BRIDGE_HOST, () => feed.system(`listening on ${BRIDGE_HOST}:${BRIDGE_PORT}`));
}
