// 기본 모드: 최소화된 Chrome 창이 x.com 을 열고, 페이지가 받은 응답을 그대로 읽는다.
// 요청을 만들거나 바꾸지 않는다 — 페이지가 평소처럼 요청하고, 우리는 응답만 관찰한다.
//
// headless 를 쓰지 않는 이유: x.com 은 HeadlessChrome 을 첫 페이지부터 차단한다(ERR_HTTP_RESPONSE_CODE_FAILURE).
// UA 위조로 우회하지 않고, 일반 Chrome 을 띄운 뒤 창만 최소화한다.
// (macOS 는 화면 밖 --window-position 을 무시하고 창을 화면 안으로 되돌리므로 최소화를 쓴다)
import { spawn } from 'node:child_process';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { chromium, type BrowserContext, type Page } from 'playwright-core';
import { matchOperation } from '../shared/protocol.ts';
import type { Feed } from './feed.ts';

// 로그인 세션(쿠키)이 저장되는 전용 프로필. 평소 쓰는 Chrome 프로필과 분리되어 있다. 레포 밖에 둔다.
export const PROFILE_DIR = process.env.TL_PROFILE_DIR ?? join(homedir(), '.local', 'share', 'tl', 'chrome-profile');

const HOME_URL = 'https://x.com/home';
const VIEWPORT = { width: 1280, height: 900 };

async function open(minimized: boolean): Promise<{ context: BrowserContext; page: Page }> {
  // channel: 'chrome' → 설치된 Google Chrome 을 쓴다 (별도 브라우저 다운로드 없음)
  // --use-mock-keychain 제외: login() 에서 일반 Chrome 이 실제 키체인으로 암호화해 저장한 쿠키를 읽기 위해
  const context = await chromium.launchPersistentContext(PROFILE_DIR, {
    channel: 'chrome',
    headless: false,
    viewport: VIEWPORT,
    ignoreDefaultArgs: ['--use-mock-keychain'],
  });
  const page = context.pages()[0] ?? (await context.newPage());
  if (minimized) {
    const cdp = await context.newCDPSession(page);
    const { windowId } = await cdp.send('Browser.getWindowForTarget');
    await cdp.send('Browser.setWindowBounds', { windowId, bounds: { windowState: 'minimized' } });
    await cdp.detach();
  }
  return { context, page };
}

const isLoginUrl = (url: string) => /\/(login|i\/flow\/login)\b/.test(url) || url === 'https://x.com/';

const CHROME_PATH = process.env.TL_CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

/**
 * 로그인은 Playwright 없이 일반 Chrome 을 같은 전용 프로필로 띄워서 사람이 직접 한다.
 * Google 계정 로그인은 자동화된 브라우저(navigator.webdriver)를 거부하기 때문.
 * 사용자가 그 Chrome 을 종료(Cmd+Q)하면 세션이 프로필에 남고, 이후 watch() 가 이어서 쓴다.
 */
export async function login(feed: Feed): Promise<void> {
  feed.system('log in on the opened Chrome window, then quit it with Cmd+Q');
  await new Promise<void>((resolve, reject) => {
    const chrome = spawn(
      CHROME_PATH,
      [`--user-data-dir=${PROFILE_DIR}`, '--no-first-run', '--no-default-browser-check', 'https://x.com/login'],
      { stdio: 'ignore' },
    );
    chrome.on('error', reject);
    chrome.on('exit', () => resolve());
  });
  feed.system(`session saved to ${PROFILE_DIR}`);
}

export interface Watcher {
  more(): Promise<void>;
  refresh(): Promise<void>;
  close(): Promise<void>;
}

export async function watch(feed: Feed, options: { show: boolean }): Promise<Watcher> {
  const { context, page } = await open(!options.show);

  page.on('response', async (res) => {
    const operation = matchOperation(res.url());
    if (!operation || !res.ok()) return;
    try {
      feed.ingest({ operation, url: res.url(), capturedAt: Date.now(), body: await res.json() });
    } catch (e) {
      feed.system(`response skipped: ${(e as Error).message}`, 'WARN ');
    }
  });

  await page.goto(HOME_URL, { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(4000); // 로그인 안 된 경우 클라이언트에서 리다이렉트되는 시간
  if (isLoginUrl(page.url())) {
    await context.close();
    throw new Error('not logged in — run `npm run tl -- login` first');
  }
  await page.mouse.move(VIEWPORT.width / 2, VIEWPORT.height / 2);

  return {
    more: () => page.mouse.wheel(0, 2500), // 사람이 휠을 굴리는 것과 같은 입력 → 페이지가 다음 페이지를 요청
    refresh: async () => {
      await page.reload({ waitUntil: 'domcontentloaded' });
      await page.mouse.move(VIEWPORT.width / 2, VIEWPORT.height / 2);
    },
    close: () => context.close(),
  };
}
