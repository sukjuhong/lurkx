// 홈 탭(추천 / 팔로잉)마다 따로 두는 트윗 목록과 선택 위치. 최신 트윗이 위(0번).
import type { CapturedOperation } from '../shared/protocol.ts';
import type { HomeTab } from './browser.ts';
import type { Tweet } from './tweet.ts';

export const TAB_OF: Record<CapturedOperation, HomeTab> = { HomeTimeline: 'for-you', HomeLatestTimeline: 'following' };

const keyOf = (t: Tweet) => `${t.id}:${t.retweetedBy ?? ''}`;

export class Timeline {
  tweets: Tweet[] = [];
  /** 선택한 트윗의 위치 */
  selected = 0;
  /** 화면 맨 위에 보이는 트윗의 위치 */
  top = 0;
  private keys = new Set<string>();

  /** 중복을 빼고 시간순(최신 → 과거)으로 끼워 넣는다. 선택한 트윗은 그대로 선택된 채로 남는다. 새로 추가한 수를 돌려준다 */
  add(list: Tweet[]): number {
    const fresh = list.filter((t) => {
      const k = keyOf(t);
      if (this.keys.has(k)) return false;
      this.keys.add(k);
      return true;
    });
    if (fresh.length === 0) return 0;
    const selectedKey = this.tweets[this.selected] && keyOf(this.tweets[this.selected]!);
    const topKey = this.tweets[this.top] && keyOf(this.tweets[this.top]!);
    this.tweets = [...this.tweets, ...fresh].sort((a, b) => b.createdAt.getTime() - a.createdAt.getTime());
    const indexOf = (k: string | undefined) => (k ? this.tweets.findIndex((t) => keyOf(t) === k) : 0);
    this.selected = Math.max(0, indexOf(selectedKey));
    this.top = Math.max(0, Math.min(indexOf(topKey), this.selected));
    return fresh.length;
  }

  move(delta: number): void {
    this.selected = Math.max(0, Math.min(this.tweets.length - 1, this.selected + delta));
  }

  get current(): Tweet | undefined {
    return this.tweets[this.selected];
  }

  get atEnd(): boolean {
    return this.selected >= this.tweets.length - 1;
  }
}
