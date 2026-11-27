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
import { matchOperation, operationName } from '../shared/protocol.ts';
import type { Feed } from './feed.ts';
import { tweetUrl, type Tweet } from './tweet.ts';

// 로그인 세션(쿠키)이 저장되는 전용 프로필. 평소 쓰는 Chrome 프로필과 분리되어 있다. 레포 밖에 둔다.
export const PROFILE_DIR = process.env.TL_PROFILE_DIR ?? join(homedir(), '.local', 'share', 'tl', 'chrome-profile');

const HOME_URL = 'https://x.com/home';
const VIEWPORT = { width: 1280, height: 900 };

interface Opened {
  context: BrowserContext;
  /** 홈 타임라인 탭 */
  page: Page;
  /** 트윗 상세(답글)를 여는 탭. 홈 탭의 스크롤 위치를 잃지 않으려고 따로 둔다 */
  detailPage: Page;
  /** 특정 사람의 글(프로필)을 여는 탭. 상세를 열어도 프로필 스크롤 위치를 잃지 않게 따로 둔다 */
  profilePage: Page;
}

async function open(minimized: boolean): Promise<Opened> {
  // channel: 'chrome' → 설치된 Google Chrome 을 쓴다 (별도 브라우저 다운로드 없음)
  // --use-mock-keychain 제외: login() 에서 일반 Chrome 이 실제 키체인으로 암호화해 저장한 쿠키를 읽기 위해
  const context = await chromium.launchPersistentContext(PROFILE_DIR, {
    channel: 'chrome',
    headless: false,
    viewport: VIEWPORT,
    ignoreDefaultArgs: ['--use-mock-keychain'],
  });
  const page = context.pages()[0] ?? (await context.newPage());
  // 탭을 새로 열면 최소화가 풀리므로, 상세용·프로필용 탭도 최소화하기 전에 미리 연다
  // (같은 창의 뒤쪽 탭이 되어도 Playwright 가 포커스를 흉내 내서 홈 탭은 계속 visible 로 동작한다)
  const detailPage = await context.newPage();
  const profilePage = await context.newPage();
  if (minimized) {
    const cdp = await context.newCDPSession(page);
    const { windowId } = await cdp.send('Browser.getWindowForTarget');
    await cdp.send('Browser.setWindowBounds', { windowId, bounds: { windowState: 'minimized' } });
    await cdp.detach();
  }
  return { context, page, detailPage, profilePage };
}

const isLoginUrl = (url: string) => /\/(login|i\/flow\/login)\b/.test(url) || url === 'https://x.com/';

const CHROME_PATH = process.env.TL_CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

/** 전용 프로필에 x.com 로그인 세션이 없을 때. 호출하는 쪽이 login() 을 띄우고 다시 시도한다 */
export class NotLoggedInError extends Error {
  constructor() {
    super('not logged in');
    this.name = 'NotLoggedInError';
  }
}

/**
 * 로그인은 Playwright 없이 일반 Chrome 을 같은 전용 프로필로 띄워서 사람이 직접 한다.
 * Google 계정 로그인은 자동화된 브라우저(navigator.webdriver)를 거부하기 때문.
 * 사용자가 그 Chrome 을 종료(Cmd+Q)하면 세션이 프로필에 남고, 이후 watch() 가 이어서 쓴다.
 */
export async function login(feed: Pick<Feed, 'system'>, options: { signal?: AbortSignal } = {}): Promise<void> {
  feed.system('log in on the opened Chrome window, then quit it with Cmd+Q');
  await new Promise<void>((resolve, reject) => {
    const chrome = spawn(
      CHROME_PATH,
      [`--user-data-dir=${PROFILE_DIR}`, '--no-first-run', '--no-default-browser-check', 'https://x.com/login'],
      { stdio: 'ignore' },
    );
    // 기다리다 취소(Ctrl+C)하면 로그인 창도 닫는다
    const abort = () => chrome.kill();
    options.signal?.addEventListener('abort', abort, { once: true });
    chrome.on('error', reject);
    chrome.on('exit', () => {
      options.signal?.removeEventListener('abort', abort);
      resolve();
    });
  });
  feed.system(`session saved to ${PROFILE_DIR}`);
}

export interface MoreResult {
  /** 받은 타임라인 응답 수 (0 이면 다음 페이지 요청이 나가지 않았거나 응답이 오지 않음) */
  pages: number;
  /** 새로 출력된 트윗 수 (중복 제외) */
  tweets: number;
}

// m 한 번: 휠을 조금씩 굴리다가 다음 페이지 응답이 오면 멈춘다. 사람이 몇 번 굴리는 정도의 양
const WHEEL_STEP_PX = 2500;
const WHEEL_STEP_INTERVAL_MS = 200;
const MAX_WHEEL_STEPS = 8;
const RESPONSE_WAIT_MS = 3000;

export type HomeTab = 'for-you' | 'following';
const TAB_INDEX: Record<HomeTab, number> = { 'for-you': 0, following: 1 };
const TAB_SELECTOR = '[data-testid="primaryColumn"] [role="tablist"] [role="tab"]';
const DETAIL_TIMEOUT_MS = 15_000;

export interface Watcher {
  more(): Promise<MoreResult>;
  refresh(): Promise<void>;
  /** 페이지에서 지금 선택된 홈 탭 (찾지 못하면 null) */
  currentTab(): Promise<HomeTab | null>;
  /** 홈 탭을 클릭해서 바꾼다. 받은 타임라인 응답 수를 돌려준다 (X 가 캐시를 쓰면 0) */
  switchTab(tab: HomeTab): Promise<number>;
  /** 트윗 페이지를 상세용 탭에서 열고 TweetDetail 응답(본문 + 답글)을 돌려준다 */
  detail(t: Pick<Tweet, 'id' | 'author'>): Promise<unknown>;
  /** 프로필용 탭에서 x.com/<아이디> 를 연다. 받은 글 목록 응답은 sink.profile 로 넘긴다. 받은 응답 수를 돌려준다 */
  profile(screenName: string): Promise<number>;
  /** 프로필용 탭을 스크롤해서 그 사람의 이전 글을 더 불러온다 */
  moreProfile(): Promise<MoreResult>;
  close(): Promise<void>;
}

// 프로필의 글 목록 응답 (게시물 탭). 답글 탭은 UserTweetsAndReplies
const PROFILE_OPERATIONS = new Set(['UserTweets', 'UserTweetsAndReplies']);
const PROFILE_TIMEOUT_MS = 15_000;

export interface Sink extends Pick<Feed, 'ingest' | 'system'> {
  /** 프로필 글 목록 응답. 새로 추가된 트윗 수를 돌려준다 */
  profile?(screenName: string, body: unknown): number;
}

export async function watch(feed: Sink, options: { show: boolean }): Promise<Watcher> {
  const { context, page, detailPage, profilePage } = await open(!options.show);
  let pages = 0;
  let tweets = 0;
  // 프로필 탭: 지금 열려 있는 아이디와 받은 응답 수
  let profileName = '';
  let profilePages = 0;
  let profileTweets = 0;

  profilePage.on('response', async (res) => {
    const op = operationName(res.url());
    if (!op || !PROFILE_OPERATIONS.has(op) || !res.ok() || !profileName) return;
    try {
      const body = await res.json();
      profilePages++;
      profileTweets += feed.profile?.(profileName, body) ?? 0;
    } catch (e) {
      feed.system(`response skipped: ${(e as Error).message}`, 'WARN ');
    }
  });

  page.on('response', async (res) => {
    const operation = matchOperation(res.url());
    if (!operation || !res.ok()) return;
    try {
      const body = await res.json();
      pages++;
      tweets += feed.ingest({ operation, url: res.url(), capturedAt: Date.now(), body });
    } catch (e) {
      feed.system(`response skipped: ${(e as Error).message}`, 'WARN ');
    }
  });

  await page.goto(HOME_URL, { waitUntil: 'domcontentloaded' });
  await page.waitForTimeout(4000); // 로그인 안 된 경우 클라이언트에서 리다이렉트되는 시간
  if (isLoginUrl(page.url())) {
    await context.close();
    throw new NotLoggedInError();
  }
  const center = () => page.mouse.move(VIEWPORT.width / 2, VIEWPORT.height / 2);
  await center();

  /** 응답이 하나라도 올 때까지 기다린다 */
  const waitForPage = async (since: number, ms: number) => {
    for (let waited = 0; pages === since && waited < ms; waited += 250) await page.waitForTimeout(250);
  };
  const waitForProfile = async (since: number, ms: number) => {
    for (let waited = 0; profilePages === since && waited < ms; waited += 250) await profilePage.waitForTimeout(250);
  };

  return {
    // 사람이 휠을 굴리는 것과 같은 입력 → 바닥에 닿으면 페이지가 스스로 다음 페이지를 요청한다
    more: async () => {
      const start = { pages, tweets };
      for (let i = 0; i < MAX_WHEEL_STEPS && pages === start.pages; i++) {
        await page.mouse.wheel(0, WHEEL_STEP_PX);
        await page.waitForTimeout(WHEEL_STEP_INTERVAL_MS);
      }
      // 요청이 나간 뒤 응답이 늦게 올 수 있으니 잠깐 더 기다린다
      await waitForPage(start.pages, RESPONSE_WAIT_MS);
      return { pages: pages - start.pages, tweets: tweets - start.tweets };
    },
    refresh: async () => {
      await page.reload({ waitUntil: 'domcontentloaded' });
      await center();
    },
    currentTab: async () => {
      const tabs = page.locator(TAB_SELECTOR);
      if ((await tabs.count()) < 2) return null;
      return (await tabs.nth(1).getAttribute('aria-selected')) === 'true' ? 'following' : 'for-you';
    },
    switchTab: async (tab) => {
      const start = pages;
      // 사람이 탭을 누르는 것과 같은 클릭. 페이지가 해당 타임라인을 스스로 요청한다
      await page.locator(TAB_SELECTOR).nth(TAB_INDEX[tab]).click({ timeout: 5000 });
      await center();
      await waitForPage(start, RESPONSE_WAIT_MS);
      return pages - start;
    },
    detail: async (t) => {
      const [res] = await Promise.all([
        detailPage.waitForResponse((r) => operationName(r.url()) === 'TweetDetail' && r.ok(), { timeout: DETAIL_TIMEOUT_MS }),
        detailPage.goto(tweetUrl(t), { waitUntil: 'domcontentloaded' }),
      ]);
      return res.json();
    },
    profile: async (screenName) => {
      profileName = screenName;
      const start = profilePages;
      // 사람이 프로필을 여는 것과 같은 페이지 이동. 페이지가 글 목록을 스스로 요청한다
      await profilePage.goto(`https://x.com/${encodeURIComponent(screenName)}`, { waitUntil: 'domcontentloaded' });
      await profilePage.mouse.move(VIEWPORT.width / 2, VIEWPORT.height / 2);
      await waitForProfile(start, PROFILE_TIMEOUT_MS);
      return profilePages - start;
    },
    moreProfile: async () => {
      const start = { pages: profilePages, tweets: profileTweets };
      for (let i = 0; i < MAX_WHEEL_STEPS && profilePages === start.pages; i++) {
        await profilePage.mouse.wheel(0, WHEEL_STEP_PX);
        await profilePage.waitForTimeout(WHEEL_STEP_INTERVAL_MS);
      }
      await waitForProfile(start.pages, RESPONSE_WAIT_MS);
      return { pages: profilePages - start.pages, tweets: profileTweets - start.tweets };
    },
    close: () => context.close(),
  };
}
