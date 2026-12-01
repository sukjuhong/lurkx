// tl — x.com 홈 타임라인을 로그처럼 보여준다.
//   npm run tl                  최소화된 Chrome 으로 타임라인 보기 (기본, 터미널 화면)
//   npm run tl -- login         로그인 창 띄우기 (계정을 바꿀 때. 처음 실행하면 로그인이 안 되어 있을 때 자동으로 뜬다)
//   npm run tl -- --show        브라우저 창을 최소화하지 않고 보기 (디버깅)
//   npm run tl -- --bridge      확장 모드: 평소 쓰는 Chrome 의 x.com 탭에서 받기 (스트림 출력)
//   --oneline                   스트림 출력에서 트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//   --dump                      받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
//   --demo                      개발 모드: Chrome·x.com 없이 합성 데이터로 띄우기 (npm run dev)
//   --version                   버전
//   update                      설치한 실행 파일을 GitHub Releases 의 최신 버전으로 바꾸기
// 출력이 터미널이면 화면을 직접 그리고(tui.ts, 키는 README 참고), 파이프로 보내면 로그 줄로 흘려 쓴다(feed.ts).
import { startBridge } from './bridge.ts';
import { login, NotLoggedInError, watch, type Sink, type Watcher } from './browser.ts';
import { demoWatcher } from './demo.ts';
import { createFeed } from './feed.ts';
import { migrateDataDir } from './paths.ts';
import { isCompiledBinary, update } from './update.ts';
import { VERSION } from './version.ts';
import { Tui } from './tui.ts';

const args = process.argv.slice(2);
const dump = args.includes('--dump');
const show = args.includes('--show');
const demo = args.includes('--demo');
const feed = createFeed({ dump, oneline: args.includes('--oneline') });

let watcher: Watcher | undefined;
let tui: Tui | undefined;
/** 로그인 창을 기다리는 중에 종료하면 그 창도 닫는다 */
const loginAbort = new AbortController();

async function shutdown(code = 0): Promise<void> {
  loginAbort.abort();
  tui?.stop();
  await watcher?.close().catch(() => {});
  process.exit(code);
}

// 예기치 않게 죽어도 터미널이 대체 화면에 갇히지 않게
process.on('exit', () => tui?.stop());
process.on('SIGINT', () => void shutdown());
process.on('SIGTERM', () => void shutdown());

// 로그인 창을 기다리는 동안 보여줄 안내 (로그 줄 모양)
const loginNotice = (retry: boolean) => [
  retry ? 'still not logged in — opening the login window again' : 'no x.com session found — opening the login window',
  '1. log in to x.com in the Chrome window',
  '2. when the home timeline shows, quit that Chrome with Cmd+Q (closing the window is not enough)',
  'feed-worker continues automatically · Ctrl+C to cancel',
];

/** 숨은 Chrome 으로 연결한다. 로그인이 안 되어 있으면 로그인 창을 띄우고, 닫히면 다시 시도한다 */
async function connect(sink: Sink): Promise<Watcher> {
  if (demo) return demoWatcher(sink);
  for (let attempt = 0; ; attempt++) {
    try {
      return await watch(sink, { show });
    } catch (e) {
      if (!(e instanceof NotLoggedInError) || loginAbort.signal.aborted) throw e;
      const notice = loginNotice(attempt > 0);
      if (tui) tui.notice(notice);
      else for (const line of notice) feed.system(line);
      await login(sink, { signal: loginAbort.signal });
      tui?.notice(null);
      sink.system('starting feed worker');
    }
  }
}

async function main(): Promise<void> {
  if (args.includes('--version') || args.includes('-v')) return void console.log(`lurkx ${VERSION}`);
  if (args[0] === 'update') {
    if (!isCompiledBinary()) throw new Error('update works for the installed executable. From source, run: git pull && npm install');
    await update();
    return;
  }
  // 개발 모드는 데이터 폴더(로그인 프로필·첫 실행 기록)를 건드리지 않는다
  if (!demo) migrateDataDir();
  if (args[0] === 'login') return login(feed);
  if (args.includes('--bridge')) return startBridge(feed);

  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    feed.system('starting feed worker');
    watcher = await connect(feed);
    feed.system('connected');
    return;
  }

  tui = new Tui({ dump, onQuit: () => void shutdown() });
  tui.start();
  // 첫 실행이면 위험 안내를 먼저 읽게 한다 (로그인 창이 뜨기 전에)
  if (!demo) await tui.welcome();
  watcher = await connect(tui);
  await tui.attach(watcher);
  if (demo) tui.system('demo mode: synthetic data, no connection to x.com');
}

main().catch((e: Error) => {
  tui?.stop();
  tui = undefined;
  feed.system(e.message, 'ERROR');
  void shutdown(1);
});
