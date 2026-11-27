export interface Media {
  type: 'photo' | 'video' | 'animated_gif';
  /** 사진 원본 또는 동영상 썸네일 (pbs.twimg.com) */
  url: string;
  /** x.com 의 해당 미디어 페이지 */
  link: string;
  width?: number;
  height?: number;
}

export interface Metrics {
  replies: number;
  retweets: number;
  quotes: number;
  likes: number;
  bookmarks: number;
  views?: number;
}

export interface Tweet {
  id: string;
  author: { screenName: string; name: string };
  text: string;
  createdAt: Date;
  mediaCount: number;
  media: Media[];
  metrics: Metrics;
  /** 내가 좋아요 했는지 */
  liked: boolean;
  /** 리트윗이면 리트윗한 사람 */
  retweetedBy?: string;
  /** 답글이면 답글 대상 */
  replyTo?: string;
  quoted?: { id: string; screenName: string; name: string; text: string; media: Media[] };
}

export const tweetUrl = (t: Pick<Tweet, 'id' | 'author'>) => `https://x.com/${t.author.screenName}/status/${t.id}`;
