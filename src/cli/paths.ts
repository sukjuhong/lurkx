// 실행 중 남기는 파일(로그인 프로필, 첫 실행 기록)을 두는 곳. 레포 밖에 둔다.
import { existsSync, lstatSync, renameSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const SHARE = join(homedir(), '.local', 'share');
export const DATA_DIR = process.env.TL_DATA_DIR ?? join(SHARE, 'lurkx');
/** 이름을 lurkx 로 바꾸기 전에 쓰던 폴더 */
const OLD_DATA_DIR = join(SHARE, 'tl');

const exists = (path: string) => {
  try {
    lstatSync(path); // 대상이 없는 심볼릭 링크(SingletonLock)도 있는 것으로 본다
    return true;
  } catch {
    return false;
  }
};

/**
 * 옛 폴더(tl)가 남아 있고 새 폴더가 없으면 통째로 옮긴다 (로그인 세션을 잃지 않게). 옮겼으면 true.
 * 폴더를 직접 지정했거나, 옛 프로필을 Chrome 이 쓰고 있으면(다른 터미널에서 실행 중) 옮기지 않는다.
 */
export function migrateDataDir(from = OLD_DATA_DIR, to = DATA_DIR, env: NodeJS.ProcessEnv = process.env): boolean {
  if (env.TL_DATA_DIR || env.TL_PROFILE_DIR) return false;
  if (existsSync(to) || !existsSync(from)) return false;
  if (exists(join(from, 'chrome-profile', 'SingletonLock'))) return false;
  renameSync(from, to);
  return true;
}
