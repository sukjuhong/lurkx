// 보스 키 화면에 흘릴 가짜 서버 로그. 화면 전환은 tui.ts 가 맡는다.
import { formatTimestamp } from './render.ts';

export type Rng = () => number;
const pick = <T>(xs: readonly T[], rng: Rng): T => xs[Math.floor(rng() * xs.length)]!;
export const randInt = (min: number, max: number, rng: Rng) => min + Math.floor(rng() * (max - min + 1));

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
  const worker = `[http-worker-${randInt(1, 8, rng)}]`;
  const roll = rng();
  if (roll < 0.55) {
    const [method, path] = pick(ROUTES, rng);
    const url = path.replace('{id}', String(randInt(1000, 99999, rng)));
    const status = rng() < 0.94 ? (method === 'POST' ? 201 : 200) : pick([400, 401, 404], rng);
    return `${ts} INFO  ${worker} ${method} ${url} ${status} ${randInt(2, 180, rng)}ms`;
  }
  if (roll < 0.85) return `${ts} DEBUG ${worker} query: ${pick(QUERIES, rng)} (${randInt(1, 40, rng)}ms)`;
  if (roll < 0.95) {
    const job = pick(JOBS, rng);
    return `${ts} INFO  [scheduler] ${job} processed=${randInt(0, 500, rng)} elapsed=${randInt(30, 2400, rng)}ms`;
  }
  return `${ts} WARN  ${worker} slow query detected (${randInt(300, 1200, rng)}ms) — consider adding an index`;
}
