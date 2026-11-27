// x.com GraphQL 타임라인 응답 → Tweet[]
// 응답 구조는 공개 스펙이 아니라 언제든 바뀔 수 있으므로, 모르는 모양은 버리고 넘어간다(throw 하지 않는다).
import type { Media, Metrics, Tweet } from './tweet.ts';

type Json = any; // 비공식 응답이라 타입을 강제하지 않는다

const TWITTER_EPOCH_MS = 1288834974657n;

/** 홈(추천·팔로잉), 트윗 상세(TweetDetail), 프로필 글 목록(UserTweets) 응답의 instructions 위치 */
function instructionsOf(body: Json): Json[] {
  return (
    body?.data?.home?.home_timeline_urt?.instructions ??
    body?.data?.threaded_conversation_with_injections_v2?.instructions ??
    // 프로필 글 목록(UserTweets): 응답마다 timeline_v2 / timeline 둘 중 하나를 쓴다
    body?.data?.user?.result?.timeline_v2?.timeline?.instructions ??
    body?.data?.user?.result?.timeline?.timeline?.instructions ??
    []
  );
}

export function parseTimeline(body: Json): Tweet[] {
  const instructions = instructionsOf(body);
  const tweets: Tweet[] = [];

  for (const ins of instructions) {
    const entries: Json[] = ins?.entries ?? (ins?.entry ? [ins.entry] : []);
    for (const entry of entries) {
      if (String(entry?.entryId ?? '').startsWith('promoted-')) continue; // 광고 제외
      for (const item of itemContents(entry?.content)) {
        if (item?.promotedMetadata) continue;
        const tweet = toTweet(item?.tweet_results?.result);
        if (tweet) tweets.push(tweet);
      }
    }
  }
  return tweets;
}

export interface Conversation {
  /** 상세를 연 트윗 (응답에서 못 찾으면 null) */
  focal: Tweet | null;
  /** 이 트윗이 답글이면, 위쪽 대화 */
  parents: Tweet[];
  replies: Tweet[];
}

// 상세 응답에서 쓰는 엔트리: 트윗 본문·상위 트윗(tweet-…)과 답글 묶음(conversationthread-…).
// 관련 트윗 추천(tweetdetailrelatedtweets-…)·커서·라벨 등은 버린다.
const CONVERSATION_ENTRY = /^(tweet|conversationthread)-/;

/** 트윗 상세(TweetDetail) 응답 → 상위 트윗 / 이 트윗 / 답글. 응답 순서가 [상위…, 이 트윗, 답글…] 이다 */
export function parseConversation(body: Json, focalId: string): Conversation {
  const tweets: Tweet[] = [];
  for (const ins of instructionsOf(body)) {
    const entries: Json[] = ins?.entries ?? (ins?.entry ? [ins.entry] : []);
    for (const entry of entries) {
      if (!CONVERSATION_ENTRY.test(String(entry?.entryId ?? ''))) continue;
      for (const item of itemContents(entry?.content)) {
        if (item?.promotedMetadata) continue;
        const tweet = toTweet(item?.tweet_results?.result);
        if (tweet) tweets.push(tweet);
      }
    }
  }
  const index = tweets.findIndex((t) => t.id === focalId);
  const focal = index >= 0 ? tweets[index]! : null;
  // 엔트리 이름이 바뀌어도 관련 트윗은 다른 대화라서 대화 id 로 한 번 더 거른다
  const sameConversation = (t: Tweet) => !focal?.conversationId || !t.conversationId || t.conversationId === focal.conversationId;
  return {
    focal,
    parents: index > 0 ? tweets.slice(0, index).filter(sameConversation) : [],
    replies: tweets.slice(index + 1).filter((t) => t.id !== focalId && sameConversation(t)),
  };
}

/** 단일 트윗 엔트리와 대화 묶음(TimelineTimelineModule) 둘 다 처리 */
function itemContents(content: Json): Json[] {
  if (content?.itemContent) return [content.itemContent];
  if (Array.isArray(content?.items)) return content.items.map((i: Json) => i?.item?.itemContent).filter(Boolean);
  return [];
}

function unwrap(result: Json): Json {
  if (result?.__typename === 'TweetWithVisibilityResults') return result.tweet;
  return result;
}

function userOf(result: Json): { screenName: string; name: string } {
  const u = result?.core?.user_results?.result;
  return {
    // 최근 응답은 core.*, 예전 응답은 legacy.* 에 있다
    screenName: u?.core?.screen_name ?? u?.legacy?.screen_name ?? 'unknown',
    name: u?.core?.name ?? u?.legacy?.name ?? '',
  };
}

export function toTweet(raw: Json): Tweet | null {
  const r = unwrap(raw);
  const legacy = r?.legacy;
  if (!legacy) return null;
  const author = userOf(r);

  const retweeted = legacy.retweeted_status_result?.result;
  if (retweeted) {
    const inner = toTweet(retweeted);
    if (inner) return { ...inner, retweetedBy: author.screenName };
  }

  const id: string = r.rest_id ?? legacy.id_str ?? '';
  const quotedRaw = unwrap(r.quoted_status_result?.result);
  const quoted = quotedRaw?.legacy
    ? {
        id: String(quotedRaw.rest_id ?? quotedRaw.legacy.id_str ?? ''),
        ...userOf(quotedRaw),
        text: textOf(quotedRaw),
        media: mediaOf(quotedRaw.legacy),
      }
    : undefined;
  const media = mediaOf(legacy);

  return {
    id,
    author,
    text: textOf(r),
    createdAt: timeOf(id, legacy.created_at),
    mediaCount: legacy.extended_entities?.media?.length ?? legacy.entities?.media?.length ?? media.length,
    media,
    metrics: metricsOf(r),
    liked: legacy.favorited === true,
    retweetedBy: undefined,
    replyTo: legacy.in_reply_to_screen_name ?? undefined,
    conversationId: legacy.conversation_id_str ?? undefined,
    quoted,
  };
}

const num = (v: unknown) => (typeof v === 'number' ? v : Number(v) || 0);

function metricsOf(r: Json): Metrics {
  const l = r.legacy;
  const views = r.views?.count;
  return {
    replies: num(l.reply_count),
    retweets: num(l.retweet_count),
    quotes: num(l.quote_count),
    likes: num(l.favorite_count),
    bookmarks: num(l.bookmark_count),
    views: views === undefined ? undefined : num(views),
  };
}

function mediaOf(legacy: Json): Media[] {
  const list: Json[] = legacy?.extended_entities?.media ?? legacy?.entities?.media ?? [];
  return list
    .filter((m) => typeof m?.media_url_https === 'string')
    .map((m) => ({
      type: m.type === 'video' || m.type === 'animated_gif' ? m.type : 'photo',
      url: m.media_url_https,
      link: m.expanded_url ?? m.media_url_https,
      width: m.original_info?.width,
      height: m.original_info?.height,
    }));
}

function textOf(r: Json): string {
  const legacy = r.legacy;
  const note = r.note_tweet?.note_tweet_results?.result; // 긴 트윗
  let text: string = note?.text ?? legacy.full_text ?? '';
  const entities = note?.entity_set ?? legacy.entities ?? {};

  for (const u of entities.urls ?? []) {
    if (u?.url) text = text.split(u.url).join(u.expanded_url ?? u.display_url ?? u.url);
  }
  // 이미지 링크(t.co)는 본문에서 지우고 media=N 으로 따로 표시한다
  for (const m of legacy.entities?.media ?? []) {
    if (m?.url) text = text.split(m.url).join('');
  }
  return decodeEntities(text).trim();
}

function decodeEntities(s: string): string {
  return s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
}

/** snowflake id 에 ms 단위 시각이 들어 있다. 실패하면 created_at 사용 */
function timeOf(id: string, createdAt: string | undefined): Date {
  if (/^\d+$/.test(id)) return new Date(Number((BigInt(id) >> 22n) + TWITTER_EPOCH_MS));
  return new Date(createdAt ? Date.parse(createdAt) : Date.now());
}
