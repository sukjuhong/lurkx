// tl — x.com 홈 타임라인을 로그처럼 보여준다.
//   npm run tl                  최소화된 Chrome 으로 타임라인 보기 (기본, 터미널 화면)
//   npm run tl -- login         처음 한 번: 창을 띄워 로그인
//   npm run tl -- --show        브라우저 창을 최소화하지 않고 보기 (디버깅)
//   npm run tl -- --bridge      확장 모드: 평소 쓰는 Chrome 의 x.com 탭에서 받기 (스트림 출력)
//   --oneline                   스트림 출력에서 트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//   --dump                      받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
// 출력이 터미널이면 화면을 직접 그리고(tui.ts, 키는 README 참고), 파이프로 보내면 로그 줄로 흘려 쓴다(feed.ts).
import { startBridge } from './bridge.ts';
import { login, watch, type Watcher } from './browser.ts';
import { createFeed } from './feed.ts';
import { Tui } from './tui.ts';

const args = process.argv.slice(2);
const dump = args.includes('--dump');
const show = args.includes('--show');
const feed = createFeed({ dump, oneline: args.includes('--oneline') });

let watcher: Watcher | undefined;
let tui: Tui | undefined;

async function shutdown(code = 0): Promise<void> {
  tui?.stop();
  await watcher?.close().catch(() => {});
  process.exit(code);
}

// 예기치 않게 죽어도 터미널이 대체 화면에 갇히지 않게
process.on('exit', () => tui?.stop());
process.on('SIGINT', () => void shutdown());
process.on('SIGTERM', () => void shutdown());

async function main(): Promise<void> {
  if (args[0] === 'login') return login(feed);
  if (args.includes('--bridge')) return startBridge(feed);

  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    feed.system('starting feed worker');
    watcher = await watch(feed, { show });
    feed.system('connected');
    return;
  }

  tui = new Tui({ dump, onQuit: () => void shutdown() });
  tui.start();
  watcher = await watch(tui, { show });
  await tui.attach(watcher);
}

main().catch((e: Error) => {
  tui?.stop();
  tui = undefined;
  feed.system(e.message, 'ERROR');
  void shutdown(1);
});
