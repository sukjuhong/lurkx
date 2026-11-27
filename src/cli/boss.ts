// 보스 키: 키 하나로 터미널 대체 화면(less·vim 이 쓰는 그 화면)으로 넘어가 가짜 서버 로그를 흘린다.
// 다시 누르면 원래 화면으로 돌아오고, 숨어 있는 동안 들어온 트윗은 그때 한꺼번에 출력한다.
// 대체 화면은 원래 스크롤백을 건드리지 않으므로, 가짜 화면에서 위로 스크롤해도 트윗이 보이지 않는다.
import { formatTimestamp } from './render.ts';

const ALT_SCREEN_ON = '\x1b[?1049h\x1b[H\x1b[2J';
const ALT_SCREEN_OFF = '\x1b[?1049l';

type Rng = () => number;
const pick = <T>(xs: readonly T[], rng: Rng): T => xs[Math.floor(rng() * xs.length)]!;
const int = (min: number, max: number, rng: Rng) => min + Math.floor(rng() * (max - min + 1));

const ROUTES = [
  ['GET', '/api/v1/users/{id}'],
  ['GET', '/api/v1/orders'],
  ['POST', '/api/v1/orders'],
  ['GET', '/api/v1/products/{id}'],
  ['PATCH', '/api/v1/users/{id}/settings'],
  ['GET', '/api/v1/notifications'],
  ['POST', '/api/v1/auth/refresh'],
  ['GET', '/health'],
] as const;
const QUERIES = [
  'SELECT u.id, u.email, u.status FROM users u WHERE u.id = ?',
  'SELECT o.* FROM orders o WHERE o.user_id = ? ORDER BY o.created_at DESC LIMIT 20',
  'UPDATE user_settings SET push_enabled = ?, updated_at = NOW() WHERE user_id = ?',
  'SELECT COUNT(*) FROM notifications WHERE user_id = ? AND read_at IS NULL',
  'INSERT INTO orders (user_id, product_id, amount, status) VALUES (?, ?, ?, ?)',
] as const;
const JOBS = ['OrderSettlementJob', 'PointExpireJob', 'PushRetryJob', 'CacheWarmupJob'] as const;

/** 그럴듯한 백엔드 로그 한 줄. rng·now 를 주입할 수 있어 테스트에서 결과가 고정된다 */
export function fakeLogLine(rng: Rng = Math.random, now: Date = new Date()): string {
  const ts = formatTimestamp(now);
  const worker = `[http-worker-${int(1, 8, rng)}]`;
  const roll = rng();
  if (roll < 0.55) {
    const [method, path] = pick(ROUTES, rng);
    const url = path.replace('{id}', String(int(1000, 99999, rng)));
    const status = rng() < 0.94 ? (method === 'POST' ? 201 : 200) : pick([400, 401, 404], rng);
    return `${ts} INFO  ${worker} ${method} ${url} ${status} ${int(2, 180, rng)}ms`;
  }
  if (roll < 0.85) return `${ts} DEBUG ${worker} query: ${pick(QUERIES, rng)} (${int(1, 40, rng)}ms)`;
  if (roll < 0.95) {
    const job = pick(JOBS, rng);
    return `${ts} INFO  [scheduler] ${job} processed=${int(0, 500, rng)} elapsed=${int(30, 2400, rng)}ms`;
  }
  return `${ts} WARN  ${worker} slow query detected (${int(300, 1200, rng)}ms) — consider adding an index`;
}

export interface Screen {
  /** 평소엔 바로 출력, 보스 모드에선 쌓아 뒀다가 돌아올 때 출력 */
  print(text: string): void;
  toggleBoss(): void;
  readonly boss: boolean;
  /** 종료 시 원래 화면으로 복구 */
  restore(): void;
}

export function createScreen(out: NodeJS.WriteStream = process.stdout): Screen {
  let boss = false;
  let pending: string[] = [];
  let timer: NodeJS.Timeout | undefined;

  // 실제 로그처럼 간격이 들쭉날쭉하게, 가끔은 몇 줄씩 몰아서
  const tick = () => {
    const burst = Math.random() < 0.15 ? int(3, 8, Math.random) : 1;
    const width = out.columns ?? 120;
    for (let i = 0; i < burst; i++) out.write(fakeLogLine().slice(0, width) + '\n');
    timer = setTimeout(tick, int(120, 900, Math.random));
  };

  const screen: Screen = {
    get boss() {
      return boss;
    },
    print(text) {
      if (boss) pending.push(text);
      else out.write(text + '\n');
    },
    toggleBoss() {
      boss = !boss;
      if (boss) {
        out.write(ALT_SCREEN_ON);
        // 화면이 비어 보이지 않게 바로 몇 줄 채운다. 시각은 지난 몇십 초에 흩어 놓아 계속 돌던 로그처럼 보이게
        const n = int(15, 30, Math.random);
        let at = Date.now() - n * 500;
        for (let i = 0; i < n; i++) {
          at += int(50, 900, Math.random);
          out.write(fakeLogLine(Math.random, new Date(Math.min(at, Date.now()))).slice(0, out.columns ?? 120) + '\n');
        }
        timer = setTimeout(tick, 300);
      } else {
        clearTimeout(timer);
        out.write(ALT_SCREEN_OFF);
        for (const t of pending) out.write(t + '\n');
        pending = [];
      }
    },
    restore() {
      if (boss) screen.toggleBoss();
    },
  };
  return screen;
}
