// 실행 중 남기는 파일(로그인 프로필, 첫 실행 기록)을 두는 곳. 레포 밖에 둔다.
import { existsSync, readlinkSync, renameSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const SHARE = join(homedir(), '.local', 'share');
export const DATA_DIR = process.env.TL_DATA_DIR ?? join(SHARE, 'lurkx');
/** 이름을 lurkx 로 바꾸기 전에 쓰던 폴더 */
const OLD_DATA_DIR = join(SHARE, 'tl');

/** Chrome 프로필의 SingletonLock(대상이 "호스트-pid" 인 심볼릭 링크)이 살아 있는 프로세스를 가리키면 그 pid */
function lockOwner(profileDir: string): number | null {
  let target: string;
  try {
    target = readlinkSync(join(profileDir, 'SingletonLock'));
  } catch {
    return null;
  }
  const pid = Number(target.slice(target.lastIndexOf('-') + 1));
  if (!Number.isInteger(pid) || pid <= 0) return null;
  try {
    process.kill(pid, 0); // 신호는 보내지 않고 살아 있는지만 본다
    return pid;
  } catch (e) {
    // EPERM: 살아 있지만 다른 사용자의 프로세스
    return (e as NodeJS.ErrnoException).code === 'EPERM' ? pid : null;
  }
}

/** 옛 폴더를 Chrome 이 쓰는 중이라 옮길 수 없을 때. 빈 새 폴더로 시작하면 로그인이 풀리므로 멈춘다 */
export class OldDataDirInUseError extends Error {
  constructor(dir: string, pid: number) {
    super(`an older lurkx is still running with ${dir} (Chrome pid ${pid}). Quit it and run again to move your login to the new folder`);
    this.name = 'OldDataDirInUseError';
  }
}

/**
 * 옛 폴더(tl)가 남아 있고 새 폴더가 없으면 통째로 옮긴다 (로그인 세션을 잃지 않게). 옮겼으면 true.
 * 폴더를 직접 지정했으면 옮기지 않는다.
 * 옛 프로필을 Chrome 이 쓰고 있으면(다른 터미널에서 실행 중) OldDataDirInUseError. 비정상 종료로 남은 잠금은 무시한다.
 */
export function migrateDataDir(from = OLD_DATA_DIR, to = DATA_DIR, env: NodeJS.ProcessEnv = process.env): boolean {
  if (env.TL_DATA_DIR || env.TL_PROFILE_DIR) return false;
  if (existsSync(to) || !existsSync(from)) return false;
  const pid = lockOwner(join(from, 'chrome-profile'));
  if (pid !== null) throw new OldDataDirInUseError(from, pid);
  renameSync(from, to);
  return true;
}
