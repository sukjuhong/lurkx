// lurkx update: GitHub 대신 로컬 HTTP 서버로 릴리스를 흉내 내서 확인한다 (네트워크 없음)
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { compareVersions, parseChecksum, targetOf, update } from './update.ts';
import { VERSION } from './version.ts';

test('버전은 package.json 과 같다', () => {
  const pkg = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8'));
  assert.equal(VERSION, pkg.version);
});

test('버전 비교·대상 이름·체크섬 파일', () => {
  assert.ok(compareVersions('v1.0.1', '1.0.0') > 0);
  assert.ok(compareVersions('1.10.0', '1.9.9') > 0);
  assert.equal(compareVersions('v1.0.0', '1.0.0'), 0);
  assert.ok(compareVersions('0.9.0', '1.0.0') < 0);
  assert.equal(targetOf('arm64'), 'aarch64-apple-darwin');
  assert.equal(targetOf('x64'), 'x86_64-apple-darwin');
  assert.throws(() => targetOf('ia32'));
  const hash = 'a'.repeat(64);
  assert.equal(parseChecksum(`${hash}  lurkx-aarch64-apple-darwin\n`), hash);
  assert.throws(() => parseChecksum('not a hash'));
});

/** releases/latest → tag 로 보내고, download/<tag>/<파일> 을 주는 가짜 GitHub */
async function fakeReleases(tag: string, files: Record<string, Buffer | string>): Promise<{ url: string; server: Server }> {
  const server = createServer((req, res) => {
    if (req.url === '/releases/latest') {
      res.writeHead(302, { location: `https://github.com/sukjuhong/lurkx/releases/tag/${tag}` }).end();
      return;
    }
    const name = req.url?.replace(`/releases/download/${tag}/`, '') ?? '';
    const body = files[name];
    if (body === undefined) return void res.writeHead(404).end();
    res.writeHead(200).end(body);
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
  const { port } = server.address() as { port: number };
  return { url: `http://127.0.0.1:${port}/releases`, server };
}

function installed(): string {
  const dir = mkdtempSync(join(tmpdir(), 'lurkx-update-'));
  const path = join(dir, 'lurkx');
  writeFileSync(path, 'old binary', { mode: 0o755 });
  return path;
}

test('update: 새 버전을 받아 체크섬을 확인하고 실행 파일을 바꾼다', async () => {
  const binary = Buffer.from('new binary');
  const sum = createHash('sha256').update(binary).digest('hex');
  const { url, server } = await fakeReleases('v1.2.0', {
    'lurkx-aarch64-apple-darwin': binary,
    'lurkx-aarch64-apple-darwin.sha256': `${sum}  lurkx-aarch64-apple-darwin\n`,
  });
  const execPath = installed();
  try {
    const got = await update({ execPath, current: '1.0.0', releasesUrl: url, arch: 'arm64', log: () => {} });
    assert.equal(got, '1.2.0');
    assert.equal(readFileSync(execPath, 'utf8'), 'new binary');
    assert.equal(statSync(execPath).mode & 0o777, 0o755);
    assert.equal(existsSync(`${execPath}.new`), false);
  } finally {
    server.close();
    rmSync(execPath, { force: true });
  }
});

test('update: 이미 최신이면 받지 않고, 체크섬이 다르면 기존 파일을 그대로 둔다', async () => {
  const { url, server } = await fakeReleases('v1.0.0', {});
  const execPath = installed();
  try {
    assert.equal(await update({ execPath, current: '1.0.0', releasesUrl: url, arch: 'arm64', log: () => {} }), null);
  } finally {
    server.close();
  }
  const bad = await fakeReleases('v2.0.0', {
    'lurkx-x86_64-apple-darwin': 'tampered',
    'lurkx-x86_64-apple-darwin.sha256': `${'0'.repeat(64)}  lurkx-x86_64-apple-darwin\n`,
  });
  try {
    await assert.rejects(update({ execPath, current: '1.0.0', releasesUrl: bad.url, arch: 'x64', log: () => {} }), /checksum mismatch/);
    assert.equal(readFileSync(execPath, 'utf8'), 'old binary');
    assert.equal(existsSync(`${execPath}.new`), false);
  } finally {
    bad.server.close();
    rmSync(execPath, { force: true });
  }
});
