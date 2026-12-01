// lurkx update: GitHub Releases 의 최신 실행 파일을 받아 지금 실행 파일을 바꾼다.
// 사용자가 이 명령을 실행할 때만 GitHub 에 요청한다 (실행할 때마다 새 버전을 확인하지 않는다).
// fetch 로 받은 파일에는 macOS 격리 표시가 붙지 않아 Gatekeeper 에 막히지 않는다 (install.sh 의 curl 과 같은 이유).
import { createHash } from 'node:crypto';
import { chmodSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { VERSION } from './version.ts';

// LURKX_RELEASES_URL: 포크의 릴리스를 쓰거나 테스트할 때
export const RELEASES_URL = process.env.LURKX_RELEASES_URL ?? 'https://github.com/sukjuhong/lurkx/releases';

/** 실행 파일 이름에 붙는 대상 (install.sh·릴리스 워크플로와 같은 이름) */
export function targetOf(arch: string = process.arch): string {
  if (arch === 'arm64') return 'aarch64-apple-darwin';
  if (arch === 'x64') return 'x86_64-apple-darwin';
  throw new Error(`unsupported CPU: ${arch}`);
}

/** "1.2.3" 끼리 비교. a 가 크면 양수 */
export function compareVersions(a: string, b: string): number {
  const pa = a.replace(/^v/, '').split('.').map(Number);
  const pb = b.replace(/^v/, '').split('.').map(Number);
  for (let i = 0; i < 3; i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** `<sha256>  <파일 이름>` (shasum 출력 모양) 에서 해시만 */
export function parseChecksum(text: string): string {
  const hash = text.trim().split(/\s+/)[0] ?? '';
  if (!/^[0-9a-f]{64}$/.test(hash)) throw new Error('invalid checksum file');
  return hash;
}

/** releases/latest 는 최신 태그 페이지(…/releases/tag/v1.2.3)로 보낸다. 그 태그 */
export async function latestTag(releasesUrl = RELEASES_URL): Promise<string> {
  const res = await fetch(`${releasesUrl}/latest`, { redirect: 'manual' });
  const location = res.headers.get('location') ?? '';
  const tag = /\/tag\/([^/?#]+)$/.exec(location)?.[1];
  if (!tag) throw new Error(`no release found (${res.status})`);
  return decodeURIComponent(tag);
}

async function download(url: string): Promise<Buffer> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`download failed: ${url} (${res.status})`);
  return Buffer.from(await res.arrayBuffer());
}

export interface UpdateOptions {
  /** 바꿀 실행 파일 (기본: 지금 실행 중인 파일) */
  execPath?: string;
  current?: string;
  releasesUrl?: string;
  arch?: string;
  log?: (line: string) => void;
}

/** 새 버전이 있으면 받아서 바꾼다. 바꿨으면 새 버전, 이미 최신이면 null */
export async function update(options: UpdateOptions = {}): Promise<string | null> {
  const {
    execPath = process.execPath,
    current = VERSION,
    releasesUrl = RELEASES_URL,
    arch = process.arch,
    log = (line) => console.log(line),
  } = options;
  const target = targetOf(arch);
  const tag = await latestTag(releasesUrl);
  if (compareVersions(tag, current) <= 0) {
    log(`lurkx ${current} is up to date`);
    return null;
  }
  const asset = `${releasesUrl}/download/${encodeURIComponent(tag)}/lurkx-${target}`;
  log(`downloading lurkx ${tag} (${target})`);
  const [binary, checksum] = await Promise.all([download(asset), download(`${asset}.sha256`)]);
  const expected = parseChecksum(checksum.toString('utf8'));
  const actual = createHash('sha256').update(binary).digest('hex');
  if (actual !== expected) throw new Error(`checksum mismatch (expected ${expected}, got ${actual})`);

  // 같은 폴더에 쓴 뒤 이름을 바꿔 한 번에 교체한다. 중간에 실패해도 기존 실행 파일은 그대로 남는다
  const temp = `${execPath}.new`;
  try {
    writeFileSync(temp, binary);
    chmodSync(temp, 0o755);
    renameSync(temp, execPath);
  } catch (e) {
    rmSync(temp, { force: true });
    throw e;
  }
  log(`updated ${execPath}: ${current} → ${tag.replace(/^v/, '')}`);
  return tag.replace(/^v/, '');
}

/** 설치한 실행 파일(deno compile)로 실행 중인지. 소스(node)에서는 바꿀 실행 파일이 없다 */
export function isCompiledBinary(): boolean {
  return 'Deno' in globalThis;
}
