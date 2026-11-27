// tl — x.com 홈 타임라인을 로그처럼 출력한다.
//   npm run tl                  최소화된 Chrome 으로 타임라인 보기 (기본)
//   npm run tl -- login         처음 한 번: 창을 띄워 로그인
//   npm run tl -- --show        브라우저 창을 최소화하지 않고 보기 (디버깅)
//   npm run tl -- --bridge      확장 모드: 평소 쓰는 Chrome 의 x.com 탭에서 받기
//   --oneline                   트윗 하나를 한 줄로 (원문 줄바꿈은 ⏎)
//   --dump                      받은 원본 응답을 .dump/ 에 저장 (파서 디버깅용, 커밋 금지)
//   실행 중 키: m=더 불러오기 r=새로고침 b/Esc=보스 키(가짜 서버 로그 화면 ↔ 원래 화면) q=종료
import { createScreen } from './boss.ts';
import { startBridge } from './bridge.ts';
import { login, watch, type Watcher } from './browser.ts';
import { createFeed } from './feed.ts';

const args = process.argv.slice(2);
const screen = createScreen();
// 예기치 않게 죽어도 터미널이 가짜 화면에 갇히지 않게
process.on('exit', () => screen.restore());
const feed = createFeed({ dump: args.includes('--dump'), oneline: args.includes('--oneline') }, screen);

// 키를 연타해도 사람 속도 이상으로 요청이 나가지 않게
const MIN_ACTION_INTERVAL_MS = 1500;

function bindKeys(w: Watcher): void {
  if (!process.stdin.isTTY) return;
  let last = 0;
  let busy = false; // m 은 응답을 기다리느라 몇 초 걸릴 수 있다. 그동안 다시 눌러도 겹쳐 실행하지 않는다
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdin.on('data', (buf: Buffer) => {
    const key = buf.toString();
    if (key === '\u0003') return void shutdown(w);
    // Esc 단독 입력만 (방향키 등은 \x1b[A 처럼 이어지는 시퀀스로 들어온다)
    if (key === 'b' || key === '\u001b') return screen.toggleBoss();
    // 가짜 화면에서는 다른 키를 모두 무시한다 (옆에서 보는 사람 앞에서 실수로 트윗이 나오지 않게)
    if (screen.boss) return;
    if (key === 'q') return void shutdown(w);
    const now = Date.now();
    if (now - last < MIN_ACTION_INTERVAL_MS) return;
    if (key === 'm' || key === ' ' || key === 'j') {
      if (busy) return;
      last = now;
      busy = true;
      feed.system('fetching next page');
      w.more()
        .then(({ pages, tweets }) => {
          const took = ((Date.now() - now) / 1000).toFixed(1);
          feed.system(pages === 0 ? `no next page received in ${took}s` : `loaded ${tweets} more tweets in ${took}s`);
        })
        .catch((e: Error) => feed.system(e.message, 'WARN '))
        .finally(() => (busy = false));
    } else if (key === 'r') {
      last = now;
      w.refresh().catch((e: Error) => feed.system(e.message, 'WARN '));
    }
  });
}

async function shutdown(w?: Watcher): Promise<void> {
  screen.restore();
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
  feed.system('connected (m=more r=refresh b=boss q=quit)');
}

main().catch((e: Error) => {
  feed.system(e.message, 'ERROR');
  process.exit(1);
});
