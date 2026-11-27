// tl — x.com 홈 타임라인을 로그처럼 출력한다.
//   npm run tl                  최소화된 Chrome 으로 타임라인 보기 (기본)
//   npm run tl -- login         처음 한 번: 창을 띄워 로그인
//   npm run tl -- --show        브라우저 창을 최소화하지 않고 보기 (디버깅)
//   npm run tl -- --bridge      확장 모드: 평소 쓰는 Chrome 의 x.com 탭에서 받기
//   --oneline                   트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//   --dump                      받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
import { startBridge } from './bridge.ts';
import { login, watch, type Watcher } from './browser.ts';
import { createFeed } from './feed.ts';

const args = process.argv.slice(2);
const feed = createFeed({ dump: args.includes('--dump'), oneline: args.includes('--oneline') });

// 키를 연타해도 사람 속도 이상으로 요청이 나가지 않게
const MIN_ACTION_INTERVAL_MS = 1500;

function bindKeys(w: Watcher): void {
  if (!process.stdin.isTTY) return;
  let last = 0;
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdin.on('data', (buf: Buffer) => {
    const key = buf.toString();
    if (key === 'q' || key === '\u0003') return void shutdown(w);
    const now = Date.now();
    if (now - last < MIN_ACTION_INTERVAL_MS) return;
    if (key === 'm' || key === ' ' || key === 'j') {
      last = now;
      w.more().catch((e: Error) => feed.system(e.message, 'WARN '));
    } else if (key === 'r') {
      last = now;
      w.refresh().catch((e: Error) => feed.system(e.message, 'WARN '));
    }
  });
}

async function shutdown(w?: Watcher): Promise<void> {
  await w?.close().catch(() => {});
  process.exit(0);
}

async function main(): Promise<void> {
  if (args[0] === 'login') return login(feed);
  if (args.includes('--bridge')) return startBridge(feed);

  feed.system('starting feed worker');
  const w = await watch(feed, { show: args.includes('--show') });
  process.on('SIGINT', () => void shutdown(w));
  process.on('SIGTERM', () => void shutdown(w));
  bindKeys(w);
  feed.system('connected (m=more r=refresh q=quit)');
}

main().catch((e: Error) => {
  feed.system(e.message, 'ERROR');
  process.exit(1);
});
