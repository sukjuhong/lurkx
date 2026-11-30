// 개발 모드(--demo): Chrome·x.com 없이 합성 데이터로 TUI 를 띄운다.
// 실제 Watcher 처럼 x.com 응답과 같은 모양의 JSON 을 만들어 넘기므로 파서·화면이 그대로 동작한다.
// 실제 덤프(.dump/)는 쓰지 않는다. 사람·글은 모두 지어낸 것이다.
import type { CapturedOperation } from '../shared/protocol.ts';
import { randInt, type Rng } from './boss.ts';
import type { HomeTab, MoreResult, Sink, Watcher } from './browser.ts';
import type { Tweet } from './tweet.ts';

const TWITTER_EPOCH_MS = 1288834974657n;
// 한 번에 받는 트윗 수, 더 불러올 수 있는 페이지 수 (그 뒤로는 끝)
const PAGE_SIZE = 20;
const MAX_PAGES = 6;
const PROFILE_PAGE_SIZE = 12;
const MAX_PROFILE_PAGES = 3;
// 응답 간격(분). 실제 타임라인처럼 들쭉날쭉하게
const GAP_MINUTES: [number, number] = [2, 40];

const USERS: [screenName: string, name: string][] = [
  ['alice', 'Alice'],
  ['bob_builds', 'Bob'],
  ['carol', 'Carol 🌿'],
  ['dave_ops', 'Dave'],
  ['eun_ji', '은지'],
  ['frank', 'Frank'],
  ['grace_dev', 'Grace'],
  ['hana', 'ハナ'],
  ['ivan', 'Ivan'],
  ['jun_k', '준'],
];

const TEXTS = [
  'what should I get for lunch',
  'deploy done\nheading home',
  'hot take: tabs are fine',
  'finally fixed the flaky test. it was the timezone. it is always the timezone',
  'coffee #3 and it is not even 11',
  '오늘 회의만 네 개 😇',
  '퇴근길 지하철에서 읽기 좋은 글 추천 받아요',
  'reading the release notes so you don\'t have to:\n1. faster builds\n2. fewer bugs\n3. new bugs',
  'is it just me or did the week go by in a blink',
  '新しいキーボードが届いた ⌨️',
  'tried the new ramen place downtown. 8/10, would slurp again',
  'TIL you can pipe almost anything into less and it will just work',
  'the 𝐁𝐄𝐒𝐓 part of friday is pretending monday does not exist',
  'shipping small and often > shipping big and rarely',
  '비 온다 우산 챙기세요 ☔',
  'my plants are thriving and my side project is not',
  'long thread incoming. or maybe not. we will see',
  'reminder: back up your stuff',
  'https://example.com/blog/terminal-tips worth a read',
  'ㅋㅋㅋㅋ 이거 진짜 웃기다',
  'pair programming with my cat. she keeps pressing esc',
  'one more feature and then I will write tests. famous last words',
];

const REPLIES = [
  'same here',
  'this is the way',
  'ㅋㅋㅋ 공감',
  'source?',
  'big if true',
  'can confirm',
  'wait, really?',
  'saving this for later',
  'lol',
  '👀',
];

/** 시드가 같으면 늘 같은 순서로 나오는 난수 (mulberry32) */
export function seededRng(seed: number): Rng {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const pick = <T>(xs: readonly T[], rng: Rng): T => xs[Math.floor(rng() * xs.length)]!;
/** 자기 글에 자기가 답글을 달지 않게 다른 사람을 고른다 */
const other = (screenName: string, rng: Rng) => pick(USERS.filter(([s]) => s !== screenName), rng);

/** 시각이 들어 있는 snowflake id. 파서는 id 에서 시각을 읽는다 */
export const snowflake = (ms: number, seq: number) => String(((BigInt(ms) - TWITTER_EPOCH_MS) << 22n) | BigInt(seq & 0x3fffff));

type Raw = Record<string, unknown>;

interface RawOptions {
  replyTo?: string;
  conversationId?: string;
  quoted?: Raw;
  retweetOf?: Raw;
}

function rawTweet(id: string, [screenName, name]: [string, string], text: string, rng: Rng, o: RawOptions = {}): Raw {
  const replies = randInt(0, 30, rng);
  return {
    __typename: 'Tweet',
    rest_id: id,
    core: { user_results: { result: { core: { screen_name: screenName, name } } } },
    views: { count: String(randInt(50, 90_000, rng)) },
    ...(o.quoted ? { quoted_status_result: { result: o.quoted } } : {}),
    legacy: {
      id_str: id,
      full_text: text,
      entities: {},
      conversation_id_str: o.conversationId ?? id,
      ...(o.replyTo ? { in_reply_to_screen_name: o.replyTo } : {}),
      ...(o.retweetOf ? { retweeted_status_result: { result: o.retweetOf } } : {}),
      reply_count: replies,
      retweet_count: randInt(0, 200, rng),
      quote_count: randInt(0, 20, rng),
      favorite_count: randInt(0, 2_000, rng),
      bookmark_count: randInt(0, 100, rng),
    },
  };
}

const authorOf = (raw: Raw) => (raw.core as { user_results: { result: { core: { screen_name: string } } } }).user_results.result.core.screen_name;

const entry = (raw: Raw) => ({ entryId: `tweet-${raw.rest_id}`, content: { itemContent: { tweet_results: { result: raw } } } });
const instructions = (raws: Raw[]) => [{ type: 'TimelineAddEntries', entries: raws.map(entry) }];

export const homeBody = (raws: Raw[]) => ({ data: { home: { home_timeline_urt: { instructions: instructions(raws) } } } });
export const profileBody = (raws: Raw[]) => ({ data: { user: { result: { timeline_v2: { timeline: { instructions: instructions(raws) } } } } } });
export const detailBody = (raws: Raw[]) => ({ data: { threaded_conversation_with_injections_v2: { instructions: instructions(raws) } } });

/** 합성 타임라인. 시드가 같으면 같은 트윗이 같은 순서로 나온다 */
export class DemoData {
  private rng: Rng;
  private seq = 0;
  /** 만든 트윗 원본 (상세를 열 때 다시 쓴다) */
  private byId = new Map<string, Raw>();
  /** 답글로 만든 트윗의 원글 */
  private parentOf = new Map<string, string>();
  /** 탭마다 가장 오래된 트윗의 시각. 더 불러오면 그보다 과거 트윗을 만든다 */
  private oldest: Record<string, number> = {};

  private now: () => number;

  constructor(seed = 1, now: () => number = Date.now) {
    this.rng = seededRng(seed);
    this.now = now;
  }

  private nextId(ms: number): string {
    return snowflake(ms, ++this.seq);
  }

  private make(ms: number, author = pick(USERS, this.rng)): Raw {
    const r = this.rng();
    const id = this.nextId(ms);
    let raw: Raw;
    if (r < 0.12) {
      // 리트윗: 다른 사람 글을 조금 전에 쓴 것으로
      const orig = rawTweet(this.nextId(ms - 60_000 * randInt(5, 120, this.rng)), pick(USERS, this.rng), pick(TEXTS, this.rng), this.rng);
      this.byId.set(String(orig.rest_id), orig);
      raw = rawTweet(id, author, `RT: ${(orig.legacy as Raw).full_text}`, this.rng, { retweetOf: orig });
    } else if (r < 0.22) {
      const quoted = rawTweet(this.nextId(ms - 60_000 * randInt(10, 300, this.rng)), pick(USERS, this.rng), pick(TEXTS, this.rng), this.rng);
      raw = rawTweet(id, author, pick(REPLIES, this.rng), this.rng, { quoted });
    } else if (r < 0.32) {
      // 답글: 상세에서 in_reply_to 로 원글이 보인다
      const parentAuthor = other(author[0], this.rng);
      const parent = rawTweet(this.nextId(ms - 60_000 * randInt(3, 60, this.rng)), parentAuthor, pick(TEXTS, this.rng), this.rng);
      this.byId.set(String(parent.rest_id), parent);
      raw = rawTweet(id, author, `@${parentAuthor[0]} ${pick(REPLIES, this.rng)}`, this.rng, {
        replyTo: parentAuthor[0],
        conversationId: String(parent.rest_id),
      });
      this.parentOf.set(id, String(parent.rest_id));
    } else {
      raw = rawTweet(id, author, pick(TEXTS, this.rng), this.rng);
    }
    this.byId.set(id, raw);
    return raw;
  }

  /** key 목록의 다음(더 과거) 페이지 */
  page(key: string, size = PAGE_SIZE, author?: [string, string]): Raw[] {
    let at = this.oldest[key] ?? this.now();
    const raws: Raw[] = [];
    for (let i = 0; i < size; i++) {
      at -= 60_000 * randInt(...GAP_MINUTES, this.rng) + randInt(0, 59_999, this.rng);
      raws.push(this.make(at, author));
    }
    this.oldest[key] = at;
    return raws;
  }

  /** 새로고침: 지금 시각 근처의 새 트윗 몇 개 */
  fresh(): Raw[] {
    const now = this.now();
    return Array.from({ length: randInt(1, 3, this.rng) }, (_, i) => this.make(now - i * randInt(5_000, 60_000, this.rng)));
  }

  /** 상세 응답의 트윗들: [원글…, 이 트윗, 답글…] */
  conversation(id: string): Raw[] {
    const focal = this.byId.get(id);
    if (!focal) return [];
    const parentId = this.parentOf.get(id);
    const parent = parentId ? this.byId.get(parentId) : undefined;
    const conversationId = String((focal.legacy as Raw).conversation_id_str ?? id);
    const screenName = authorOf(focal);
    const focalMs = Number((BigInt(id) >> 22n) + TWITTER_EPOCH_MS);
    // 답글 시각: 이 트윗과 지금 사이에 흩어 놓고 오래된 것부터
    const span = Math.max(1, this.now() - focalMs);
    const times = Array.from({ length: randInt(0, 5, this.rng) }, () => focalMs + Math.floor(this.rng() * span)).sort((a, b) => a - b);
    const replies = times.map((ms) => {
      return rawTweet(this.nextId(ms), other(screenName, this.rng), `@${screenName} ${pick(REPLIES, this.rng)}`, this.rng, {
        replyTo: screenName,
        conversationId,
      });
    });
    return [...(parent ? [parent] : []), focal, ...replies];
  }

  /** 이 아이디가 데모에 있는 사람이면 [아이디, 이름] */
  user(screenName: string): [string, string] | undefined {
    return USERS.find(([s]) => s.toLowerCase() === screenName.toLowerCase());
  }
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** 실제 watch() 대신 쓰는 가짜 Watcher. delayMs 로 응답이 오는 데 걸리는 시간을 흉내 낸다 */
export function demoWatcher(sink: Sink, options: { seed?: number; delayMs?: number } = {}): Watcher {
  const data = new DemoData(options.seed ?? 1);
  const delay = options.delayMs ?? 600;
  const pages: Record<string, number> = {};
  const loaded = new Set<HomeTab>();
  let tab: HomeTab = 'for-you';
  let profileName = '';

  const OPERATION: Record<HomeTab, CapturedOperation> = { 'for-you': 'HomeTimeline', following: 'HomeLatestTimeline' };
  const ingestPage = (t: HomeTab): MoreResult => {
    if ((pages[t] ?? 0) >= MAX_PAGES) return { pages: 0, tweets: 0 };
    pages[t] = (pages[t] ?? 0) + 1;
    loaded.add(t);
    const tweets = sink.ingest({ operation: OPERATION[t], url: '', capturedAt: Date.now(), body: homeBody(data.page(t)) });
    return { pages: 1, tweets };
  };

  // 실제로도 연결되자마자 첫 페이지가 온다
  setTimeout(() => ingestPage(tab), Math.min(delay, 300));

  return {
    async more() {
      await sleep(delay);
      return ingestPage(tab);
    },
    async refresh() {
      await sleep(delay);
      sink.ingest({ operation: OPERATION[tab], url: '', capturedAt: Date.now(), body: homeBody(data.fresh()) });
    },
    async currentTab() {
      return tab;
    },
    async switchTab(t) {
      await sleep(delay);
      tab = t;
      // 실제 x.com 처럼 처음 열 때만 응답이 오고, 다시 돌아오면 캐시를 쓴다
      return loaded.has(t) ? 0 : ingestPage(t).pages;
    },
    async detail(t: Pick<Tweet, 'id' | 'author'>) {
      await sleep(delay);
      return detailBody(data.conversation(t.id));
    },
    async profile(screenName) {
      await sleep(delay);
      profileName = screenName;
      const user = data.user(screenName);
      if (!user) return 0; // 데모에 없는 사람: 비공개·없는 계정처럼
      pages[`@${user[0]}`] = 1;
      sink.profile?.(screenName, profileBody(data.page(`@${user[0]}`, PROFILE_PAGE_SIZE, user)));
      return 1;
    },
    async moreProfile() {
      await sleep(delay);
      const user = data.user(profileName);
      const key = `@${user?.[0]}`;
      if (!user || (pages[key] ?? 0) >= MAX_PROFILE_PAGES) return { pages: 0, tweets: 0 };
      pages[key] = (pages[key] ?? 0) + 1;
      const tweets = sink.profile?.(profileName, profileBody(data.page(key, PROFILE_PAGE_SIZE, user))) ?? 0;
      return { pages: 1, tweets };
    },
    async close() {},
  };
}
