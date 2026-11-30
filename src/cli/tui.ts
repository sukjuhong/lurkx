// 터미널 화면: less·tig 처럼 대체 화면(alternate screen)을 통째로 그린다.
//   feed   — 트윗 목록. j/k 로 고르고 Enter 로 상세
//   detail — 트윗 하나를 로그 이벤트처럼 펼쳐 보기 + 답글
//   photo  — 첨부 사진을 터미널에 그리기 (지원하는 터미널만)
//   welcome — 첫 실행 안내 (계정 잠김 위험·기본 키). Enter 로 확인하면 다시 안 나온다
//   boss   — 어느 화면에서든 b/Esc: 가짜 서버 로그. 다시 누르면 하던 화면으로
// 색은 쓰지 않고 흐리게/굵게/반전만 쓴다.
import { spawn } from 'node:child_process';
import type { CapturePayload } from '../shared/protocol.ts';
import { fakeLogLine, randInt } from './boss.ts';
import type { HomeTab, Watcher } from './browser.ts';
import { dumpPayload } from './feed.ts';
import { clearImages, detectImageProtocol, encodeImage, fetchImage, fitCells, imageUrl, kittyPlace, kittyTransmit } from './image.ts';
import { helpView, type HelpSection } from './help.ts';
import { hintKeyAt, parseClick, parseKeys } from './keys.ts';
import { findMatch, highlight, matchPosition } from './search.ts';
import { parseConversation, parseTimeline } from './parse.ts';
import { cleanText, detailLines, detailView, formatTimestamp, parseThumbMark, tweetBlock } from './render.ts';
import { TAB_OF, Timeline } from './store.ts';
import { tweetUrl, type Media, type Tweet } from './tweet.ts';
import { displayWidth, padWidth, truncateWidth, wrap } from './width.ts';
import { markWelcomeSeen, welcomeSeen, welcomeView } from './welcome.ts';

const ESC = '\x1b[';
const dim = (s: string) => `${ESC}2m${s}${ESC}0m`;
const bold = (s: string) => `${ESC}1m${s}${ESC}0m`;
const reverse = (s: string) => `${ESC}7m${s}${ESC}0m`;
// 검색 일치 표시: 밑줄만 켜고 끈다 (흐리게·반전 같은 바깥 스타일은 유지)
const underline = (s: string) => `${ESC}4m${s}${ESC}24m`;

/** 긴 로그 줄은 폭에 맞춰 접고, 이어지는 줄은 들여 쓴다 */
function wrapLog(line: string, width: number): string[] {
  const [first = '', ...rest] = wrap(line, width);
  return [first, ...rest.flatMap((l) => wrap(l, width - 4).map((x) => '    ' + x))];
}

// 키를 연타해도 사람 속도 이상으로 x.com 에 요청이 나가지 않게
const MIN_ACTION_INTERVAL_MS = 1500;
const HALF_PAGE_TWEETS = 5;
// x.com 요청이 진행되는 동안 상태 표시줄에 돌리는 스피너 (npm 등 CLI 도구가 쓰는 점자 스피너)
const SPINNER = '⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏';
const SPINNER_INTERVAL_MS = 100;
const WHEEL_LINES = 3;
// 상태 표시줄 왼쪽 끝의 뒤로 안내. 트랙패드에는 뒤로 버튼이 없어서 마우스로 돌아갈 곳을 눈에 보이게 둔다
const BACK_HINT = ' ‹ back ';
// 상세 화면 썸네일: 원본 비율대로 최대 24x8 칸(칸은 세로가 가로의 2배) 안에 그린다
const THUMB_MAX_COLS = 24;
const THUMB_ROWS = 8;
const THUMB_INDENT = 4;
// 스크롤이 이만큼 멈췄을 때만 썸네일을 그린다 (스크롤하는 동안 이미지를 계속 보내지 않도록)
const THUMB_DEBOUNCE_MS = 150;
// 이 시간 동안 입력이 없으면 보스 화면으로 (TL_IDLE_SECONDS, 0 이면 끔)
const DEFAULT_IDLE_SECONDS = 60;

export function idleSeconds(env: NodeJS.ProcessEnv = process.env): number {
  const raw = env.TL_IDLE_SECONDS;
  if (raw === undefined || raw.trim() === '') return DEFAULT_IDLE_SECONDS;
  const n = Number(raw);
  return Number.isFinite(n) && n >= 0 ? n : DEFAULT_IDLE_SECONDS;
}

type Mode = 'feed' | 'detail' | 'photo' | 'help' | 'welcome';
type Replies = Tweet[] | 'loading' | 'failed';
interface Detail {
  tweet: Tweet;
  parents: Tweet[];
  replies: Replies;
}
/** 답글로 들어갈 때 쌓아 두는 이전 상세 화면 상태. q 로 돌아오면 그대로 복원한다 */
interface DetailFrame {
  detail: Detail;
  scroll: number;
  thumbs: boolean;
  selected: number | null;
}

const TAB_LABEL: Record<HomeTab, string> = { 'for-you': 'for-you', following: 'following' };

export class Tui {
  private out = process.stdout;
  private timelines: Record<HomeTab, Timeline> = { 'for-you': new Timeline(), following: new Timeline() };
  /** 화면에 보여주는 탭. f 를 누르면 바로 바뀐다 */
  private tab: HomeTab | null = null;
  /** 숨은 Chrome 페이지에서 실제로 선택된 탭. 클릭이 끝나야 바뀐다 */
  private pageTab: HomeTab | null = null;
  private mode: Mode = 'feed';
  private boss = false;
  private bossLines: string[] = [];
  private bossTimer: NodeJS.Timeout | undefined;
  private watcher: Watcher | undefined;
  private status = 'starting feed worker';
  private details = new Map<string, Detail>();
  private detail: Detail | undefined;
  private detailScroll = 0;
  /** 상세 화면에서 고른 답글·상위 트윗 (detailView 의 blocks 위치). null 이면 고르지 않음 */
  private detailSelected: number | null = null;
  private detailStack: DetailFrame[] = [];
  private photos: Media[] = [];
  private photoIndex = 0;
  /** ? 도움말: 닫으면 돌아갈 화면과 스크롤 위치 */
  private helpReturn: Exclude<Mode, 'help' | 'welcome'> = 'feed';
  private helpScroll = 0;
  /** 첫 실행 안내: 스크롤 위치와 확인(Enter)을 기다리는 쪽 */
  private welcomeScroll = 0;
  private welcomeDone: (() => void) | undefined;
  private imageProtocol = detectImageProtocol();
  /** 상세 화면 썸네일. 상세를 열 때마다 꺼진 상태로 시작하고, p 를 눌렀을 때만 그린다 */
  private thumbs = false;
  private thumbTimer: NodeJS.Timeout | undefined;
  private paintSeq = 0;
  private imagesOnScreen = false;
  private kittyIds = new Map<string, number>();
  private renderQueued = false;
  private queue: Promise<void> = Promise.resolve();
  private pending = new Set<string>();
  private lastAction = 0;
  private spinnerFrame = 0;
  /** 목록이 비어 있을 때 대신 보여줄 안내 (로그인 대기 등). 줄마다 로그 줄 모양으로 그린다 */
  private noticeLines: string[] | null = null;
  private noticeSince = new Date();
  /** 빈 목록의 'loading …' 줄에 찍을 시각 (다시 그릴 때마다 바뀌지 않게) */
  private loadingSince = new Date();
  private spinnerTimer: NodeJS.Timeout | undefined;
  private started = false;
  /** 상태 표시줄 입력줄: / 검색어 또는 @ 아이디 (null 이면 입력 중 아님) */
  private input: { kind: '/' | '@'; text: string } | null = null;
  /** 지금 보고 있는 사람의 아이디 (null 이면 홈 목록). 사람별 목록은 실행 중 기억한다 */
  private viewProfile: string | null = null;
  private profiles = new Map<string, Timeline>();
  /** 첫 페이지를 받은 사람 */
  private profileLoaded = new Set<string>();
  /** 숨은 Chrome 의 프로필 탭에 지금 열려 있는 사람 */
  private pageProfile: string | null = null;
  /** 마지막으로 실행한 검색어. 목록에서 일치 부분을 밑줄로 표시하고 n/N 에 쓴다 */
  private query = '';
  /** 마우스 클릭용: 목록 화면의 줄(0부터)마다 그려진 트윗 위치, 상태 표시줄 오른쪽 안내와 시작 칸 */
  private rowTweet: number[] = [];
  private hints = { start: 0, text: '' };
  /** 상태 표시줄 왼쪽 ‹ back 의 폭 (0 이면 없음) */
  private backWidth = 0;
  private idleMs = idleSeconds() * 1000;
  private idleTimer: NodeJS.Timeout | undefined;

  private options: { dump: boolean; onQuit: () => void };

  constructor(options: { dump: boolean; onQuit: () => void }) {
    this.options = options;
  }

  // ── 데이터 받기 (watch() 가 부른다) ──────────────────────────────

  ingest(payload: CapturePayload): number {
    if (this.options.dump) dumpPayload(payload);
    const tab = TAB_OF[payload.operation];
    // X 는 마지막에 고른 탭을 기억하므로, 처음 받은 응답의 탭이 지금 탭이다
    this.tab ??= tab;
    this.pageTab ??= tab;
    const added = this.timelines[tab].add(parseTimeline(payload.body));
    if (added > 0) this.render();
    return added;
  }

  /** 목록이 비어 있을 때 보여줄 안내를 바꾼다 (null 이면 지움) */
  notice(lines: string[] | null): void {
    this.noticeLines = lines;
    this.noticeSince = new Date();
    this.render(true);
  }

  /** 프로필 글 목록 응답 (watch() 가 부른다) */
  profile(screenName: string, body: unknown): number {
    if (this.options.dump) dumpPayload({ capturedAt: Date.now(), operation: 'UserTweets', body });
    const added = this.profileTimeline(screenName).add(parseTimeline(body));
    if (added > 0) this.render();
    return added;
  }

  private profileTimeline(screenName: string): Timeline {
    const key = screenName.toLowerCase();
    let tl = this.profiles.get(key);
    if (!tl) this.profiles.set(key, (tl = new Timeline()));
    return tl;
  }

  system(message: string, level: string = 'INFO '): void {
    this.status = level.trim() === 'INFO' ? message : `${level.trim()}: ${message}`;
    this.render();
  }

  // ── 시작 / 종료 ──────────────────────────────────────────────────

  start(): void {
    this.started = true;
    // 대체 화면, 커서 숨김, 마우스 휠(SGR) 받기
    this.out.write(`${ESC}?1049h${ESC}?25l${ESC}?1000h${ESC}?1006h${ESC}2J`);
    process.stdin.setRawMode(true);
    process.stdin.resume();
    process.stdin.on('data', (buf: Buffer) => {
      for (const key of parseKeys(buf.toString('utf8'))) this.onKey(key);
    });
    this.out.on('resize', () => this.render(true));
    this.resetIdle();
    this.render();
  }

  /** 입력이 없으면 자동으로 보스 화면으로 바꾸는 타이머를 다시 맞춘다 */
  private resetIdle(): void {
    clearTimeout(this.idleTimer);
    if (this.idleMs <= 0) return;
    this.idleTimer = setTimeout(() => {
      if (this.started && !this.boss) this.toggleBoss();
    }, this.idleMs);
    this.idleTimer.unref();
  }

  stop(): void {
    if (!this.started) return;
    this.started = false;
    clearTimeout(this.bossTimer);
    clearTimeout(this.idleTimer);
    clearInterval(this.spinnerTimer);
    this.out.write(`${clearImages(this.imageProtocol)}${ESC}?1000l${ESC}?1006l${ESC}?25h${ESC}?1049l`);
    if (process.stdin.isTTY) process.stdin.setRawMode(false);
  }

  /** 처음 실행이면 안내 화면을 보여주고 Enter 를 누를 때까지 기다린다. 이미 봤으면 바로 끝난다 */
  welcome(): Promise<void> {
    if (welcomeSeen()) return Promise.resolve();
    this.mode = 'welcome';
    this.render(true);
    return new Promise((resolve) => {
      this.welcomeDone = resolve;
    });
  }

  async attach(w: Watcher): Promise<void> {
    this.watcher = w;
    const tab = await w.currentTab().catch(() => null);
    if (tab) this.tab = this.pageTab = tab;
    this.system('connected');
  }

  // ── x.com 에 요청이 나가는 동작: 하나씩, 사람 속도로 ───────────────

  private enqueue(kind: string, run: (w: Watcher) => Promise<void>): void {
    const w = this.watcher;
    if (!w || this.pending.has(kind)) return;
    this.pending.add(kind);
    this.updateSpinner();
    this.queue = this.queue
      .then(async () => {
        const wait = this.lastAction + MIN_ACTION_INTERVAL_MS - Date.now();
        if (wait > 0) await new Promise((r) => setTimeout(r, wait));
        this.lastAction = Date.now();
        await run(w);
      })
      .catch((e: Error) => this.system(e.message.split('\n')[0]!, 'WARN '))
      .finally(() => {
        this.pending.delete(kind);
        this.updateSpinner();
        this.render();
      });
  }

  /** 진행 중인 요청이 있으면 스피너를 돌리고, 없으면 멈춘다 */
  private updateSpinner(): void {
    if (this.pending.size > 0 && !this.spinnerTimer) {
      this.spinnerTimer = setInterval(() => {
        this.spinnerFrame = (this.spinnerFrame + 1) % SPINNER.length;
        // 사진 화면은 다시 그리면 이미지를 또 보내므로 돌리지 않는다
        if (!this.boss && this.mode !== 'photo') this.render();
      }, SPINNER_INTERVAL_MS);
    } else if (this.pending.size === 0 && this.spinnerTimer) {
      clearInterval(this.spinnerTimer);
      this.spinnerTimer = undefined;
    }
  }

  /** 상태 표시줄 메시지 앞에 붙는 스피너 */
  private get busyMark(): string {
    return this.pending.size > 0 ? `${SPINNER[this.spinnerFrame]} ` : '';
  }

  private get timeline(): Timeline {
    if (this.viewProfile) return this.profileTimeline(this.viewProfile);
    return this.timelines[this.tab ?? 'for-you'];
  }

  // ── 특정 사람의 글 (#7) ──────────────────────────────────────────

  /** @아이디 또는 상세의 u: 그 사람의 글 목록을 연다. 한 번 받은 사람은 요청 없이 바로 보여준다 */
  private openProfile(raw: string): void {
    const name = raw.trim().replace(/^@/, '');
    if (!/^[A-Za-z0-9_]{1,15}$/.test(name)) return this.system(`invalid id: ${raw}`, 'WARN ');
    const key = name.toLowerCase();
    this.viewProfile = name;
    this.mode = 'feed';
    this.detailStack = [];
    this.loadingSince = new Date();
    this.profileTimeline(name);
    if (!this.profileLoaded.has(key)) {
      this.enqueue(`profile:${key}`, async (w) => {
        this.system(`opening @${name}`);
        const n = await w.profile(name);
        this.pageProfile = key;
        if (n === 0) return this.system(`no tweets from @${name} (protected or not found?)`, 'WARN ');
        this.profileLoaded.add(key);
        this.system(`@${name}`);
      });
    } else {
      this.system(`@${name}`);
    }
    this.render();
  }

  /** 프로필 탭이 다른 사람을 보고 있으면 먼저 그 사람으로 다시 연다 */
  private async ensureProfilePage(w: Watcher, name: string): Promise<void> {
    const key = name.toLowerCase();
    if (this.pageProfile === key) return;
    await w.profile(name);
    this.pageProfile = key;
  }

  private loadMore(): void {
    const tl = this.timeline;
    const name = this.viewProfile;
    this.enqueue('more', async (w) => {
      const before = tl.tweets.length;
      const start = Date.now();
      this.system('fetching next page');
      let pages: number;
      if (name) {
        await this.ensureProfilePage(w, name);
        ({ pages } = await w.moreProfile());
      } else {
        ({ pages } = await w.more());
      }
      const took = ((Date.now() - start) / 1000).toFixed(1);
      this.system(pages === 0 ? `no next page received in ${took}s` : `loaded ${tl.tweets.length - before} more tweets in ${took}s`);
    });
  }

  private refresh(): void {
    const name = this.viewProfile;
    this.enqueue('refresh', async (w) => {
      this.system('refreshing');
      if (name) {
        // 프로필은 다시 열면 최신 글을 받는다
        await w.profile(name);
        this.pageProfile = name.toLowerCase();
      } else {
        await w.refresh();
      }
      this.system('refreshed');
    });
  }

  /** f: 화면은 바로 바꾸고, 숨은 Chrome 의 탭 클릭은 뒤에서 한다 */
  private switchTab(): void {
    this.tab = (this.tab ?? 'for-you') === 'for-you' ? 'following' : 'for-you';
    this.loadingSince = new Date();
    this.system(`switching to ${TAB_LABEL[this.tab]}`);
    this.syncPageTab();
  }

  /** 페이지 탭을 화면 탭에 맞춘다. f 를 연달아 눌러도 실행 시점의 화면 탭으로 한 번만 클릭한다 */
  private syncPageTab(): void {
    this.enqueue('tab', async (w) => {
      const target = this.tab;
      if (!target || target === this.pageTab) return;
      try {
        await w.switchTab(target);
        this.pageTab = target;
        if (this.tab === target) this.system(`switched to ${TAB_LABEL[target]}`);
      } catch (e) {
        // 클릭이 실패하면 화면도 페이지에 맞춰 되돌린다
        this.tab = this.pageTab;
        throw e;
      } finally {
        this.render();
      }
      // 클릭하는 사이에 f 를 또 눌렀으면 한 번 더 맞춘다
      if (this.tab !== this.pageTab) queueMicrotask(() => this.syncPageTab());
    });
  }

  /** 목록에서 연다: 스택을 비우고 새로 시작 */
  private openDetail(t: Tweet): void {
    this.detailStack = [];
    this.showDetail(t);
  }

  /** 상세 화면에서 고른 답글·상위 트윗으로 들어간다: 지금 화면을 스택에 쌓는다 */
  private enterSelected(): void {
    const d = this.detail;
    if (!d) return;
    const block = this.selectableBlocks()[this.detailSelected ?? -1];
    if (!block) return this.system('select a reply with ] / [ first');
    this.detailStack.push({ detail: d, scroll: this.detailScroll, thumbs: this.thumbs, selected: this.detailSelected });
    this.showDetail(block.tweet);
  }

  /** 한 단계 뒤로: 스택이 비어 있으면 목록으로 */
  private detailBack(): void {
    const frame = this.detailStack.pop();
    if (!frame) {
      this.mode = 'feed';
      return;
    }
    this.detail = frame.detail;
    this.detailScroll = frame.scroll;
    this.thumbs = frame.thumbs;
    this.detailSelected = frame.selected;
  }

  private selectableBlocks() {
    const d = this.detail;
    if (!d) return [];
    return detailView(d.tweet, this.cols, d.replies, d.parents, this.thumbsEnabled ? THUMB_ROWS : 0).blocks;
  }

  /** ] / [ : 답글·상위 트윗을 하나씩 고르고, 화면 밖이면 그 헤더가 위쪽에 오도록 스크롤 */
  private selectBlock(dir: 1 | -1): void {
    const blocks = this.selectableBlocks();
    if (blocks.length === 0) return this.system('no replies to select');
    const cur = this.detailSelected;
    const next = cur === null ? (dir === 1 ? 0 : blocks.length - 1) : Math.max(0, Math.min(blocks.length - 1, cur + dir));
    this.detailSelected = next;
    const line = blocks[next]!.line;
    if (line < this.detailScroll || line >= this.detailScroll + this.listHeight - 2) this.detailScroll = Math.max(0, line - 1);
  }

  private showDetail(t: Tweet): void {
    this.mode = 'detail';
    this.detailScroll = 0;
    this.detailSelected = null;
    this.thumbs = false;
    let d = this.details.get(t.id);
    if (!d || d.replies === 'failed') {
      d = { tweet: t, parents: [], replies: 'loading' };
      this.details.set(t.id, d);
      const detail = d;
      this.enqueue(`detail:${t.id}`, async (w) => {
        try {
          const body = await w.detail(t);
          if (this.options.dump) dumpPayload({ capturedAt: Date.now(), operation: 'TweetDetail', body });
          const c = parseConversation(body, t.id);
          if (c.focal) detail.tweet = { ...c.focal, retweetedBy: t.retweetedBy };
          detail.parents = c.parents;
          detail.replies = c.replies;
        } catch (e) {
          detail.replies = 'failed';
          throw e;
        } finally {
          this.render();
        }
      });
    }
    this.detail = d;
    this.render();
  }

  /** p: 첨부 아래에 미리보기를 펼치거나 접는다. 펼칠 때 첨부가 화면 밖이면 그 위치로 스크롤한다 */
  private toggleThumbs(): void {
    const d = this.detail;
    if (!d) return;
    if (d.tweet.media.length + (d.tweet.quoted?.media.length ?? 0) === 0) return this.system('no attachments');
    if (this.imageProtocol === 'none') return this.system("this terminal can't draw images — o: open in browser");
    this.thumbs = !this.thumbs;
    if (this.thumbs) {
      const all = detailLines(d.tweet, this.cols, d.replies, d.parents, THUMB_ROWS);
      const first = all.findIndex((l) => parseThumbMark(l) !== null);
      // 첨부 줄(미리보기 바로 위)부터 미리보기 끝까지 보이게
      if (first >= 0 && (first - 1 < this.detailScroll || first + THUMB_ROWS > this.detailScroll + this.listHeight)) {
        this.detailScroll = Math.max(0, first - 2);
      }
    }
    this.render();
  }

  private openPhotos(): void {
    const d = this.detail;
    if (!d) return;
    const media = [...d.tweet.media, ...(d.tweet.quoted?.media ?? [])];
    if (media.length === 0) return this.system('no attachments');
    this.photos = media;
    this.photoIndex = 0;
    this.mode = 'photo';
    this.render(true);
  }

  private openInBrowser(url: string): void {
    const cmd = process.platform === 'darwin' ? 'open' : 'xdg-open';
    spawn(cmd, [url], { stdio: 'ignore', detached: true }).on('error', () => this.system(`cannot open ${url}`, 'WARN ')).unref();
  }

  // ── 키 ───────────────────────────────────────────────────────────

  private onKey(key: string): void {
    // 키·마우스 입력은 모두 활동으로 본다
    this.resetIdle();
    if (key === 'ctrl-c') return this.options.onQuit();
    // 보스 키는 어느 화면에서든 같은 키로 동작해야 한다. 다만 입력줄(/ @)에서는 b 가 글자이므로 Esc 만
    if (key === 'esc' || (key === 'b' && (this.input === null || this.boss))) return this.toggleBoss();
    // 가짜 화면에서는 다른 키를 모두 무시한다 (옆에서 보는 사람 앞에서 실수로 트윗이 나오지 않게)
    if (this.boss) return;
    const click = parseClick(key);
    if (click) return this.onClick(click.x, click.y);
    if (key === 'mouseback') return this.onMouseBack();
    if (key === 'mouse') return;
    if (this.input !== null) return this.onInputKey(key);
    if (this.mode === 'welcome') return this.onWelcomeKey(key);
    if (key === '?' && this.mode !== 'help') return this.openHelp();
    if (this.mode === 'feed') this.onFeedKey(key);
    else if (this.mode === 'detail') this.onDetailKey(key);
    else if (this.mode === 'help') this.onHelpKey(key);
    else this.onPhotoKey(key);
  }

  // ── 마우스 (#17) ─────────────────────────────────────────────────

  /**
   * 왼쪽 클릭. 안 고른 트윗을 누르면 고르고, 고른 트윗을 다시 누르면 연다 (그래서 더블클릭 = 고르고 열기).
   * 상태 표시줄의 `q:back`·`?:help` 같은 안내를 누르면 그 키를 누른 것과 같다. x, y 는 1부터
   */
  private onClick(x: number, y: number): void {
    // 입력줄(/ @)을 쓰는 중에는 무시한다
    if (this.input !== null) return;
    if (y === this.rows) {
      if (x - 1 < this.backWidth) return this.onKey('q');
      const key = hintKeyAt(this.hints.text, x - 1 - this.hints.start);
      if (key) this.onKey(key);
      return;
    }
    const row = y - 1;
    if (this.mode === 'feed') {
      const tl = this.timeline;
      const index = this.rowTweet[row];
      if (index === undefined || !tl.tweets[index]) return;
      if (index === tl.selected) return this.openDetail(tl.tweets[index]!);
      tl.selected = index;
      return this.render();
    }
    if (this.mode === 'detail') {
      const line = this.detailScroll + row;
      const index = this.selectableBlocks().findIndex((b) => line >= b.line && line < b.end);
      if (index < 0) return;
      if (index === this.detailSelected) return this.enterSelected();
      this.detailSelected = index;
      return this.render();
    }
  }

  /**
   * 마우스 옆 뒤로 버튼: q 와 같은 "뒤로". 다만 홈 목록에서는 q 가 종료라서 아무것도 하지 않는다
   * (실수로 눌러 꺼지지 않게). 첫 실행 안내에서도 q 가 종료라 무시한다
   */
  private onMouseBack(): void {
    if (this.input !== null || this.mode === 'welcome') return;
    if (this.mode === 'feed' && !this.viewProfile) return;
    this.onKey('q');
  }

  private onFeedKey(key: string): void {
    const tl = this.timeline;
    switch (key) {
      case 'j': case 'down': case 'wheeldown':
        if (tl.atEnd) this.loadMore();
        else tl.move(1);
        break;
      case 'k': case 'up': case 'wheelup': tl.move(-1); break;
      case 'ctrl-d': case 'pagedown': case 'space':
        if (tl.atEnd) this.loadMore();
        else tl.move(HALF_PAGE_TWEETS);
        break;
      case 'ctrl-u': case 'pageup': tl.move(-HALF_PAGE_TWEETS); break;
      case 'g': case 'home': tl.move(-tl.tweets.length); break;
      case 'G': case 'end': tl.move(tl.tweets.length); break;
      case 'enter': case 'l': case 'right': if (tl.current) this.openDetail(tl.current); return;
      case 'o': if (tl.current) this.openInBrowser(tweetUrl(tl.current)); return;
      case 'm': this.loadMore(); return;
      case 'r': this.refresh(); return;
      case 'f':
        if (this.viewProfile) return this.system('q: back to home timeline first');
        this.switchTab();
        return;
      case '/': this.input = { kind: '/', text: '' }; break;
      case '@': this.input = { kind: '@', text: '' }; break;
      case 'n': return this.searchNext(1);
      case 'N': return this.searchNext(-1);
      case 'q':
        // 사람의 글을 보고 있으면 홈 목록으로, 아니면 종료
        if (this.viewProfile) {
          this.viewProfile = null;
          this.system('home timeline');
          break;
        }
        return this.options.onQuit();
      default: return;
    }
    this.render();
  }

  // ── 검색 (#3) ────────────────────────────────────────────────────

  /** 상태 표시줄 입력줄: / 는 검색, @ 는 그 사람의 글 열기 */
  private onInputKey(key: string): void {
    const input = this.input;
    if (!input) return;
    switch (key) {
      case 'enter':
        this.input = null;
        if (input.kind === '@') {
          if (input.text.trim()) this.openProfile(input.text);
          return;
        }
        this.query = cleanText(input.text);
        if (!this.query) this.system('search cleared');
        else this.searchNext(1, true);
        break;
      case 'backspace':
        // 빈 상태에서 지우면 취소
        if (input.text === '') this.input = null;
        else input.text = Array.from(input.text).slice(0, -1).join('');
        break;
      case 'ctrl-g': case 'ctrl-u':
        this.input = null;
        break;
      case 'space': input.text += ' '; break;
      default:
        // 글자 하나(한글 등 조합이 끝난 글자 포함)만 받는다. 방향키 등 이름 있는 키는 무시
        if (Array.from(key).length === 1 && key >= ' ') input.text += key;
        else return;
    }
    this.render();
  }

  /** dir 방향으로 다음 일치로 이동. first: 새 검색이라 지금 트윗부터 본다 */
  private searchNext(dir: 1 | -1, first = false): void {
    if (!this.query) return this.system('no previous search (/ to search)');
    const tl = this.timeline;
    const hit = findMatch(tl.tweets, this.query, tl.selected, dir, first);
    if (!hit) return this.system(`pattern not found: ${this.query}`);
    tl.selected = hit.index;
    const { nth, total } = matchPosition(tl.tweets, this.query, hit.index);
    const wrapped = hit.wrapped ? (dir === 1 ? ' (wrapped to top)' : ' (wrapped to bottom)') : '';
    this.system(`/${this.query} ${nth}/${total}${wrapped}`);
  }

  private onDetailKey(key: string): void {
    const page = Math.max(1, Math.floor(this.listHeight / 2));
    switch (key) {
      case 'j': case 'down': this.detailScroll++; break;
      case 'k': case 'up': this.detailScroll--; break;
      case 'wheeldown': this.detailScroll += WHEEL_LINES; break;
      case 'wheelup': this.detailScroll -= WHEEL_LINES; break;
      case 'ctrl-d': case 'pagedown': case 'space': this.detailScroll += page; break;
      case 'ctrl-u': case 'pageup': this.detailScroll -= page; break;
      case 'g': case 'home': this.detailScroll = 0; break;
      case 'G': case 'end': this.detailScroll = Number.MAX_SAFE_INTEGER; break;
      case 'p': return this.toggleThumbs();
      case 'P': return this.openPhotos();
      case ']': case 'tab': this.selectBlock(1); break;
      case '[': case 'shift-tab': this.selectBlock(-1); break;
      case 'enter': case 'l': case 'right': return this.enterSelected();
      case 'u': if (this.detail) this.openProfile(this.detail.tweet.author.screenName); return;
      case 'o': {
        // 답글을 골라 두었으면 그 트윗을, 아니면 지금 트윗을 연다
        const picked = this.selectableBlocks()[this.detailSelected ?? -1]?.tweet;
        const t = picked ?? this.detail?.tweet;
        if (t) this.openInBrowser(tweetUrl(t));
        return;
      }
      case 'q': case 'h': case 'left': case 'backspace': this.detailBack(); break;
      default: return;
    }
    this.render();
  }

  // ── 도움말 (#14) ────────────────────────────────────────────────

  /** 지금 화면의 키 설명이 위에 오도록 연다 */
  private openHelp(): void {
    if (this.mode === 'help' || this.mode === 'welcome') return;
    this.helpReturn = this.mode;
    const section: HelpSection = this.mode === 'feed' ? (this.viewProfile ? 'profile' : 'feed') : this.mode;
    const at = helpView(this.cols).sections[section] ?? 0;
    this.helpScroll = section === 'feed' ? 0 : Math.max(0, at - 1);
    this.mode = 'help';
    this.render(true);
  }

  private onHelpKey(key: string): void {
    const page = Math.max(1, Math.floor(this.listHeight / 2));
    switch (key) {
      case 'j': case 'down': this.helpScroll++; break;
      case 'k': case 'up': this.helpScroll--; break;
      case 'wheeldown': this.helpScroll += WHEEL_LINES; break;
      case 'wheelup': this.helpScroll -= WHEEL_LINES; break;
      case 'ctrl-d': case 'pagedown': case 'space': this.helpScroll += page; break;
      case 'ctrl-u': case 'pageup': this.helpScroll -= page; break;
      case 'g': case 'home': this.helpScroll = 0; break;
      case 'G': case 'end': this.helpScroll = Number.MAX_SAFE_INTEGER; break;
      case 'q': case '?': case 'h': case 'backspace':
        this.mode = this.helpReturn;
        // 사진 화면은 이미지를 다시 그려야 하므로 지우고 새로
        return this.render(true);
      default: return;
    }
    this.render();
  }

  private paintHelp(): void {
    const width = this.cols;
    const { lines: all, sections } = helpView(width);
    const height = this.listHeight;
    this.helpScroll = Math.max(0, Math.min(this.helpScroll, all.length - height));
    const titles = new Set(Object.values(sections));
    const lines = all.slice(this.helpScroll, this.helpScroll + height).map((l, i) => {
      const t = truncateWidth(l, width);
      // man 페이지처럼 섹션 제목(NAME, KEYS, LIST …)은 굵게
      return titles.has(this.helpScroll + i) || /^[A-Z]/.test(t) ? bold(t) : t;
    });
    const end = Math.min(all.length, this.helpScroll + height);
    this.paint(lines, this.statusLine(` Manual page feed-worker(1) line ${end}/${all.length}`, 'j/k q:close '));
  }

  private onWelcomeKey(key: string): void {
    const page = Math.max(1, Math.floor(this.listHeight / 2));
    switch (key) {
      case 'j': case 'down': this.welcomeScroll++; break;
      case 'k': case 'up': this.welcomeScroll--; break;
      case 'wheeldown': this.welcomeScroll += WHEEL_LINES; break;
      case 'wheelup': this.welcomeScroll -= WHEEL_LINES; break;
      case 'ctrl-d': case 'pagedown': case 'space': this.welcomeScroll += page; break;
      case 'ctrl-u': case 'pageup': this.welcomeScroll -= page; break;
      case 'enter':
        markWelcomeSeen();
        this.mode = 'feed';
        this.welcomeDone?.();
        this.welcomeDone = undefined;
        return this.render(true);
      // 확인하지 않고 끝내면 다음에 다시 보여준다
      case 'q': return this.options.onQuit();
      default: return;
    }
    this.render();
  }

  private paintWelcome(): void {
    const width = this.cols;
    const all = welcomeView(width);
    const height = this.listHeight;
    this.welcomeScroll = Math.max(0, Math.min(this.welcomeScroll, all.length - height));
    const lines = all.slice(this.welcomeScroll, this.welcomeScroll + height).map((l) => {
      const t = truncateWidth(l, width);
      return /^[A-Z]/.test(t) ? bold(t) : t;
    });
    const end = Math.min(all.length, this.welcomeScroll + height);
    this.paint(lines, this.statusLine(` Manual page feed-worker(7) line ${end}/${all.length}`, 'enter:continue q:quit '));
  }

  private onPhotoKey(key: string): void {
    switch (key) {
      case 'l': case 'j': case 'right': case 'down': case 'space':
        this.photoIndex = (this.photoIndex + 1) % this.photos.length;
        break;
      case 'h': case 'k': case 'left': case 'up':
        this.photoIndex = (this.photoIndex - 1 + this.photos.length) % this.photos.length;
        break;
      case 'o': { const m = this.photos[this.photoIndex]; if (m) this.openInBrowser(m.link); return; }
      case 'q': case 'backspace': case 'P': this.mode = 'detail'; break;
      default: return;
    }
    this.render(true);
  }

  private toggleBoss(): void {
    this.boss = !this.boss;
    clearTimeout(this.bossTimer);
    if (this.boss) {
      // 화면이 비어 보이지 않게 바로 채운다. 시각은 지난 몇십 초에 흩어 놓아 계속 돌던 로그처럼 보이게
      // 지금 시각에서 거슬러 올라가며 찍고 뒤집는다 (시각이 겹치지 않게)
      let at = Date.now();
      this.bossLines = [];
      for (let i = 0; i < this.rows; i++) {
        this.bossLines.unshift(fakeLogLine(Math.random, new Date(at)));
        at -= randInt(50, 900, Math.random);
      }
      this.bossTick();
    }
    this.render(true);
  }

  private bossTick(): void {
    // 실제 로그처럼 간격이 들쭉날쭉하게, 가끔은 몇 줄씩 몰아서
    this.bossTimer = setTimeout(() => {
      const burst = Math.random() < 0.15 ? randInt(3, 8, Math.random) : 1;
      for (let i = 0; i < burst; i++) this.bossLines.push(fakeLogLine());
      this.bossLines = this.bossLines.slice(-this.rows);
      this.render();
      this.bossTick();
    }, randInt(120, 900, Math.random));
  }

  // ── 그리기 ───────────────────────────────────────────────────────

  private get rows(): number {
    return this.out.rows ?? 24;
  }
  private get cols(): number {
    return this.out.columns ?? 80;
  }
  /** 마지막 줄은 상태 표시줄 */
  private get listHeight(): number {
    return Math.max(1, this.rows - 1);
  }

  /** 여러 번 불려도 한 번만 그린다. clear: 이미지 등 남은 것을 지우고 새로 그린다 */
  render(clear = false): void {
    if (!this.started) return;
    if (clear) this.out.write(`${clearImages(this.imageProtocol)}${ESC}2J`);
    if (this.renderQueued) return;
    this.renderQueued = true;
    setImmediate(() => {
      this.renderQueued = false;
      if (!this.started) return;
      if (this.boss) return this.paint(this.bossLines.slice(-this.rows).map((l) => truncateWidth(l, this.cols)), null);
      if (this.mode === 'photo') return this.paintPhoto();
      if (this.mode === 'detail') return this.paintDetail();
      if (this.mode === 'help') return this.paintHelp();
      if (this.mode === 'welcome') return this.paintWelcome();
      this.paintFeed();
    });
  }

  /** 화면 전체를 덮어쓴다. status 가 null 이면 상태 표시줄 없이 lines 로만 채운다 */
  private paint(lines: string[], status: string | null): void {
    this.paintSeq++;
    clearTimeout(this.thumbTimer);
    if (this.imagesOnScreen) {
      // iterm 방식 이미지는 아래에서 글자를 덮어쓰면 지워지고, kitty 는 따로 지워야 한다
      this.out.write(clearImages(this.imageProtocol));
      this.imagesOnScreen = false;
    }
    const height = status === null ? this.rows : this.listHeight;
    const body = Array.from({ length: height }, (_, i) => (lines[i] ?? '') + `${ESC}K`);
    if (status !== null) body.push(status + `${ESC}K`);
    this.out.write(`${ESC}H` + body.join('\r\n'));
  }

  /** 뒤로 갈 곳이 있는 화면인지 (홈 목록·첫 실행 안내는 q 가 종료라 없음) */
  private get canGoBack(): boolean {
    if (this.mode === 'welcome') return false;
    return this.mode !== 'feed' || this.viewProfile !== null;
  }

  private statusLine(left: string, right: string): string {
    const width = this.cols;
    const r = displayWidth(right) + 1 < width / 2 ? right : '';
    const back = this.canGoBack ? BACK_HINT : '';
    this.backWidth = displayWidth(back);
    const l = padWidth(back + (back ? left.trimStart() : left), Math.max(0, width - displayWidth(r)));
    // 안내를 클릭할 수 있게 위치를 기억한다
    this.hints = { start: displayWidth(l), text: r };
    return dim(l + r);
  }

  private tweetLines(t: Tweet, selected: boolean): string[] {
    const width = this.cols;
    const b = tweetBlock(t, width);
    const plain = `${b.prefix} ${b.who}${b.meta ? ' ' + b.meta : ''}`;
    let header: string;
    if (selected) header = reverse(padWidth(plain, width));
    else if (displayWidth(plain) > width) header = dim(truncateWidth(plain, width));
    else header = `${dim(b.prefix)} ${bold(b.who)}${b.meta ? ' ' + dim(b.meta) : ''}`;
    const mark = (l: string) => (this.query ? highlight(l, this.query, underline) : l);
    return [
      header,
      ...b.body.map((l) => mark(truncateWidth(l, width))),
      ...b.quote.map((l) => dim(mark(truncateWidth(l, width)))),
    ];
  }

  private paintFeed(): void {
    const tl = this.timeline;
    const height = this.listHeight;
    // 선택한 트윗이 화면 안에 들어오도록 맨 위 위치를 조정
    if (tl.selected < tl.top) tl.top = tl.selected;
    const heightOf = (i: number) => this.tweetLines(tl.tweets[i]!, false).length;
    while (tl.top < tl.selected) {
      let used = 0;
      for (let i = tl.top; i <= tl.selected; i++) used += heightOf(i);
      if (used <= height) break;
      tl.top++;
    }
    const lines: string[] = [];
    this.rowTweet = [];
    for (let i = tl.top; i < tl.tweets.length && lines.length < height; i++) {
      const block = this.tweetLines(tl.tweets[i]!, i === tl.selected);
      lines.push(...block);
      this.rowTweet.push(...block.map(() => i));
    }
    if (tl.tweets.length === 0 && this.noticeLines) {
      for (const l of this.noticeLines) lines.push(...wrapLog(`${formatTimestamp(this.noticeSince)} INFO  [bootstrap] ${l}`, this.cols));
    } else if (tl.tweets.length === 0) {
      const what = this.viewProfile
        ? `loading @${this.viewProfile}…`
        : this.tab ? `loading ${TAB_LABEL[this.tab]}…` : 'waiting for timeline…';
      lines.push(dim(`${formatTimestamp(this.loadingSince)} INFO  [bootstrap] ${what}`));
    }

    const tab = this.viewProfile ? `@${this.viewProfile}` : this.tab ? TAB_LABEL[this.tab] : '…';
    const pos = tl.tweets.length ? `${tl.selected + 1}/${tl.tweets.length}` : '0/0';
    // 검색어 입력 중에는 상태 표시줄이 입력줄이 된다 (less 처럼)
    const status =
      this.input !== null
        ? `${this.input.kind}${this.input.text}${reverse(' ')}` +
          dim(`  enter: ${this.input.kind === '@' ? 'open' : 'search'}  backspace on empty: cancel`)
        : this.statusLine(
            ` feed-worker.log [${tab}] ${pos} — ${this.busyMark}${this.status}`,
            this.viewProfile ? 'j/k enter q:home ?:help ' : 'j/k enter f:tab ?:help ',
          );
    this.paint(lines.slice(0, height), status);
  }

  private get thumbsEnabled(): boolean {
    return this.thumbs && this.imageProtocol !== 'none';
  }

  private paintDetail(): void {
    const d = this.detail;
    if (!d) return;
    const width = this.cols;
    const view = detailView(d.tweet, width, d.replies, d.parents, this.thumbsEnabled ? THUMB_ROWS : 0);
    const all = view.lines;
    const selectedLine = this.detailSelected === null ? -1 : (view.blocks[this.detailSelected]?.line ?? -1);
    const height = this.listHeight;
    this.detailScroll = Math.max(0, Math.min(this.detailScroll, all.length - height));
    const visible = all.slice(this.detailScroll, this.detailScroll + height);
    // 썸네일 자리: 화면 안에 통째로 들어오는 것만 그린다 (iterm 방식은 이미지를 잘라 그릴 수 없다)
    const thumbs: { index: number; screenRow: number }[] = [];
    const lines = visible.map((l, i) => {
      const mark = parseThumbMark(l);
      if (mark) {
        const top = i - mark.row;
        if (top >= 0 && top + THUMB_ROWS <= height) {
          if (mark.row === 0) thumbs.push({ index: mark.index, screenRow: top });
          return '';
        }
        // 걸쳐 있으면 처음 보이는 줄에만 안내
        return i === 0 || mark.row === 0 ? dim(' '.repeat(THUMB_INDENT) + '[preview — scroll to show]') : '';
      }
      if (this.detailScroll + i === selectedLine) return reverse(padWidth(l, width));
      const t = truncateWidth(l, width);
      // key/value 의 key 는 흐리게
      const kv = /^([a-z_.]+:?)( +)(.*)$/.exec(t);
      return kv && !t.startsWith(' ') ? dim(kv[1]! + kv[2]!) + kv[3]! : t;
    });
    const media = [...d.tweet.media, ...(d.tweet.quoted?.media ?? [])];
    const end = Math.min(all.length, this.detailScroll + height);
    const photos = media.length ? `p:${this.thumbs ? 'hide' : 'show'} photos ` : '';
    const hints = `j/k ]/[ ${photos}q:back ?:help `;
    const depth = this.detailStack.length > 0 ? ` depth=${this.detailStack.length + 1}` : '';
    this.paint(lines, this.statusLine(` event ${d.tweet.id}${depth} ${end}/${all.length} — ${this.busyMark}${this.status}`, hints));
    if (thumbs.length === 0) return;
    const seq = this.paintSeq;
    this.thumbTimer = setTimeout(() => this.drawThumbs(seq, thumbs.map((x) => ({ ...x, media: media[x.index]! }))), THUMB_DEBOUNCE_MS);
  }

  /** kitty 는 처음 한 번만 데이터를 보내고 이후에는 위치만 지정한다. iterm 방식은 매번 보낸다 */
  private imageEscape(url: string, data: Buffer, cols: number, rows: number): string {
    if (this.imageProtocol !== 'kitty') return encodeImage(data, this.imageProtocol, cols, rows);
    let id = this.kittyIds.get(url);
    let out = '';
    if (id === undefined) {
      id = this.kittyIds.size + 1;
      this.kittyIds.set(url, id);
      out += kittyTransmit(data, id);
    }
    return out + kittyPlace(id, cols, rows);
  }

  /** paint 이후 화면이 바뀌지 않았을 때만 그린다 (seq 로 확인) */
  private drawThumbs(seq: number, thumbs: { media: Media; screenRow: number }[]): void {
    for (const { media, screenRow } of thumbs) {
      const url = imageUrl(media, this.imageProtocol, '240x240');
      const { cols, rows } = fitCells(media.width, media.height, THUMB_MAX_COLS, THUMB_ROWS);
      fetchImage(url)
        .then((data) => {
          if (seq !== this.paintSeq || !this.started || this.boss || this.mode !== 'detail') return;
          const image = this.imageEscape(url, data, cols, rows);
          this.out.write(`${ESC}s${ESC}${screenRow + 1};${THUMB_INDENT + 1}H${image}${ESC}u`);
          this.imagesOnScreen = true;
        })
        .catch(() => {}); // 미리보기라 실패해도 조용히 넘어간다 (p 로 크게 볼 때 오류를 보여준다)
    }
  }

  private paintPhoto(): void {
    const m = this.photos[this.photoIndex];
    if (!m) return;
    const label = `${m.type} ${this.photoIndex + 1}/${this.photos.length}${m.type !== 'photo' ? ' (thumbnail, o: play in browser)' : ''}`;
    const status = this.statusLine(` attachment ${label}`, 'h/l q:back ?:help ');
    if (this.imageProtocol === 'none') {
      return this.paint(
        [`this terminal can't draw images (TL_IMAGE=iterm|kitty to force)`, '', m.link, '', 'press o to open in the browser'],
        status,
      );
    }
    this.paint([dim('loading image…')], status);
    const seq = this.paintSeq;
    const index = this.photoIndex;
    const { cols, rows } = fitCells(m.width, m.height, this.cols, this.listHeight);
    const url = imageUrl(m, this.imageProtocol);
    fetchImage(url)
      .then((data) => {
        // 받는 사이에 다른 화면으로 갔으면 그리지 않는다
        if (seq !== this.paintSeq || !this.started || this.boss || this.mode !== 'photo' || this.photoIndex !== index) return;
        this.out.write(`${ESC}H${ESC}2K${this.imageEscape(url, data, cols, rows)}`);
        this.imagesOnScreen = true;
      })
      .catch((e: Error) => this.system(`image: ${e.message}`, 'WARN '));
  }
}
