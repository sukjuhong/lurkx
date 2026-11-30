// 실행 중 남기는 파일(로그인 프로필, 첫 실행 기록)을 두는 곳. 레포 밖에 둔다.
// 이름을 lurkx 로 바꾸기 전에 만든 로그인 세션을 잃지 않게 폴더 이름은 tl 그대로 둔다.
import { homedir } from 'node:os';
import { join } from 'node:path';

export const DATA_DIR = process.env.TL_DATA_DIR ?? join(homedir(), '.local', 'share', 'tl');
