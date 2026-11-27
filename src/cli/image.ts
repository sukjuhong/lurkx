// 터미널에 사진을 그린다. 지원하는 터미널에서만, 사진 보기 화면(p)에서만 쓴다.
//   iterm: iTerm2 inline image (OSC 1337). iTerm2·WezTerm, xterm.js image addon 을 켠 터미널(Orca 등)
//   kitty: kitty graphics protocol. kitty·Ghostty
// TL_IMAGE=iterm|kitty|none 으로 강제할 수 있다.
import type { Media } from './tweet.ts';

export type ImageProtocol = 'iterm' | 'kitty' | 'none';

export function detectImageProtocol(env: NodeJS.ProcessEnv = process.env): ImageProtocol {
  const forced = env.TL_IMAGE;
  if (forced === 'iterm' || forced === 'kitty' || forced === 'none') return forced;
  const program = env.TERM_PROGRAM ?? '';
  if (env.KITTY_WINDOW_ID || program === 'ghostty' || env.TERM === 'xterm-kitty' || env.TERM === 'xterm-ghostty') return 'kitty';
  if (program === 'iTerm.app' || program === 'WezTerm' || env.ORCA_APP_VERSION) return 'iterm';
  return 'none';
}

/** 터미널 칸은 대략 세로가 가로의 2배라서, 이미지 비율을 유지하며 maxCols x maxRows 안에 맞춘다 */
export function fitCells(width: number | undefined, height: number | undefined, maxCols: number, maxRows: number) {
  if (!width || !height) return { cols: maxCols, rows: maxRows };
  const aspect = height / width / 2; // 칸 단위 세로/가로
  let cols = maxCols;
  let rows = Math.round(cols * aspect);
  if (rows > maxRows) {
    rows = maxRows;
    cols = Math.max(1, Math.round(rows / aspect));
  }
  return { cols: Math.max(1, cols), rows: Math.max(1, rows) };
}

/**
 * pbs.twimg.com 은 format·name 파라미터로 형식과 크기를 고를 수 있다. kitty 는 PNG 만 받는다.
 * medium: 긴 변 1200px (사진 화면), 240x240: 비율 유지하며 240px 안에 맞춘 미리보기 (상세 화면, 10KB 안팎).
 * (thumb 은 정사각형으로 잘리고, 동영상 썸네일에서는 404 라 쓰지 않는다)
 */
export function imageUrl(m: Pick<Media, 'url'>, protocol: ImageProtocol, size: 'medium' | '240x240' = 'medium'): string {
  const u = new URL(m.url);
  const ext = /\.(jpe?g|png|webp)$/i.exec(u.pathname)?.[1];
  if (ext) u.pathname = u.pathname.slice(0, -(ext.length + 1));
  u.search = '';
  u.searchParams.set('format', protocol === 'kitty' ? 'png' : 'jpg');
  u.searchParams.set('name', size);
  return u.toString();
}

const KITTY_CHUNK = 4096;

/** 현재 커서 위치에 cols x rows 칸 크기로 이미지를 그리는 이스케이프 시퀀스 */
export function encodeImage(data: Buffer, protocol: ImageProtocol, cols: number, rows: number): string {
  const b64 = data.toString('base64');
  if (protocol === 'iterm') {
    return `\x1b]1337;File=inline=1;size=${data.length};width=${cols};height=${rows};preserveAspectRatio=1:${b64}\x07`;
  }
  if (protocol === 'kitty') {
    let out = '';
    for (let i = 0; i < b64.length; i += KITTY_CHUNK) {
      const more = i + KITTY_CHUNK < b64.length ? 1 : 0;
      const head = i === 0 ? `a=T,f=100,q=2,c=${cols},r=${rows},m=${more}` : `m=${more}`;
      out += `\x1b_G${head};${b64.slice(i, i + KITTY_CHUNK)}\x1b\\`;
    }
    return out;
  }
  return '';
}

/** kitty: 이미지를 id 로 한 번만 보내 두고(화면에는 안 그림), 이후에는 kittyPlace 로 위치만 지정해서 그린다 */
export function kittyTransmit(data: Buffer, id: number): string {
  const b64 = data.toString('base64');
  let out = '';
  for (let i = 0; i < b64.length; i += KITTY_CHUNK) {
    const more = i + KITTY_CHUNK < b64.length ? 1 : 0;
    const head = i === 0 ? `a=t,f=100,i=${id},q=2,m=${more}` : `m=${more}`;
    out += `\x1b_G${head};${b64.slice(i, i + KITTY_CHUNK)}\x1b\\`;
  }
  return out;
}

/** 현재 커서 위치에 보내 둔 이미지를 그린다. 커서는 움직이지 않는다(C=1) */
export function kittyPlace(id: number, cols: number, rows: number): string {
  return `\x1b_Ga=p,i=${id},c=${cols},r=${rows},C=1,q=2\x1b\\`;
}

/** 그려 둔 이미지를 화면에서 지운다. kitty 는 보내 둔 데이터는 남기고 화면에 그린 것만 지운다. iterm 방식은 글자를 덮어쓰면 지워진다 */
export function clearImages(protocol: ImageProtocol): string {
  return protocol === 'kitty' ? '\x1b_Ga=d,d=a,q=2\x1b\\' : '';
}

const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
const cache = new Map<string, Promise<Buffer>>();

/** 공개 CDN(pbs.twimg.com) 이미지를 받는다. 같은 사진은 한 번만 받는다 */
export function fetchImage(url: string): Promise<Buffer> {
  let p = cache.get(url);
  if (!p) {
    p = (async () => {
      // 응답에 들어 있던 URL 이라도 X 이미지 CDN 이 아니면 받지 않는다
      if (!/(^|\.)twimg\.com$/.test(new URL(url).hostname)) throw new Error('unexpected image host');
      const res = await fetch(url, { signal: AbortSignal.timeout(15_000) });
      if (!res.ok) throw new Error(`image ${res.status}`);
      const buf = Buffer.from(await res.arrayBuffer());
      if (buf.length > MAX_IMAGE_BYTES) throw new Error('image too large');
      return buf;
    })();
    p.catch(() => cache.delete(url));
    cache.set(url, p);
  }
  return p;
}
