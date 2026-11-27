export interface Tweet {
  id: string;
  author: { screenName: string; name: string };
  text: string;
  createdAt: Date;
  mediaCount: number;
  /** 리트윗이면 리트윗한 사람 */
  retweetedBy?: string;
  quoted?: { screenName: string; text: string };
}
