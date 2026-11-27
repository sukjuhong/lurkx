// 터미널 표시 폭 계산과 줄바꿈. 한글·한자·이모지는 2칸.
const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

const WIDE =
  /[ᄀ-ᅟ⺀-〾ぁ-㏿㐀-䶿一-鿿ꥠ-꥿가-힣豈-﫿︰-﹏＀-｠￠-￦]|[\u{20000}-\u{3FFFD}]/u;
const PICTOGRAPHIC = /\p{Extended_Pictographic}/u;
const ZERO_WIDTH = /^[\p{Mn}\p{Me}\p{Cf}]+$/u;

export function graphemes(s: string): string[] {
  return Array.from(segmenter.segment(s), (x) => x.segment);
}

export function charWidth(g: string): number {
  const cp = g.codePointAt(0) ?? 0;
  if (cp < 0x20 || ZERO_WIDTH.test(g)) return 0;
  if (PICTOGRAPHIC.test(g) && (cp >= 0x1f000 || g.includes('️'))) return 2;
  return WIDE.test(g) ? 2 : 1;
}

export function displayWidth(s: string): number {
  let w = 0;
  for (const g of graphemes(s)) w += charWidth(g);
  return w;
}

/** 공백 기준으로 줄바꿈하고, 한 단어가 폭보다 길면 글자 단위로 자른다. 원문의 줄바꿈은 유지한다. */
export function wrap(text: string, width: number): string[] {
  const lines: string[] = [];
  for (const paragraph of text.split('\n')) {
    let line = '';
    let w = 0;
    const flush = () => {
      lines.push(line.trimEnd());
      line = '';
      w = 0;
    };
    for (const token of paragraph.split(/(?<= )/)) {
      const tw = displayWidth(token.trimEnd());
      if (w > 0 && w + tw > width) flush();
      if (tw > width) {
        for (const g of graphemes(token)) {
          const cw = charWidth(g);
          if (w + cw > width) flush();
          if (w === 0 && g === ' ') continue;
          line += g;
          w += cw;
        }
      } else {
        const piece = w === 0 ? token.trimStart() : token; // 줄 머리의 공백은 버린다
        line += piece;
        w += displayWidth(piece);
      }
    }
    flush();
  }
  return lines;
}

/** 표시 폭 기준으로 자른다 (넘치면 마지막에 …) */
export function truncateWidth(s: string, width: number): string {
  if (displayWidth(s) <= width) return s;
  let out = '';
  let w = 0;
  for (const g of graphemes(s)) {
    const cw = charWidth(g);
    if (w + cw > width - 1) break;
    out += g;
    w += cw;
  }
  return out + '…';
}

/** 표시 폭이 width 가 되도록 오른쪽을 공백으로 채운다 (넘치면 자른다) */
export function padWidth(s: string, width: number): string {
  const t = truncateWidth(s, width);
  return t + ' '.repeat(Math.max(0, width - displayWidth(t)));
}
