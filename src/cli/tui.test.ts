import { test } from 'node:test';
import assert from 'node:assert/strict';
import { HELP, helpView } from './help.ts';
import { fitCells, imageUrl } from './image.ts';
import { displayWidth } from './width.ts';
import { hintKeyAt, parseClick, parseKeys } from './keys.ts';
import { findMatch, highlight, matches, matchPosition } from './search.ts';
import { idleSeconds } from './tui.ts';
import { Timeline } from './store.ts';
import type { Tweet } from './tweet.ts';
import { markWelcomeSeen, welcomeSeen, welcomeView } from './welcome.ts';
import { existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { migrateDataDir, OldDataDirInUseError } from './paths.ts';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

test('마우스: 왼쪽 클릭 좌표, 옆 뒤로 버튼은 뒤로, 오른쪽 버튼(터미널 메뉴)·뗌·드래그·가운데 버튼·Shift+클릭은 무시', () => {
  assert.deepEqual(parseKeys('\x1b[<0;12;5M\x1b[<0;12;5m'), ['click:12:5', 'mouse']);
  assert.deepEqual(parseKeys('\x1b[<2;1;1M\x1b[<128;1;1M\x1b[<128;1;1m'), ['mouse', 'mouseback', 'mouse']);
  assert.deepEqual(parseKeys('\x1b[<1;1;1M\x1b[<32;3;3M\x1b[<4;1;1M'), ['mouse', 'mouse', 'mouse']);
  assert.deepEqual(parseClick('click:12:5'), { x: 12, y: 5 });
  assert.equal(parseClick('j'), null);
});

test('상태 표시줄 안내 클릭: 키:설명 은 그 키, j/k 처럼 묶인 것은 누를 수 없음', () => {
  const hints = 'j/k enter q:back ?:help ';
  const at = (word: string) => hintKeyAt(hints, hints.indexOf(word) + 1);
  assert.equal(at('j/k'), null);
  assert.equal(at('enter'), 'enter');
  assert.equal(at('q:back'), 'q');
  assert.equal(at('?:help'), '?');
  assert.equal(hintKeyAt(hints, hints.length - 1), null); // 끝 공백
  assert.equal(hintKeyAt('enter:continue q:quit ', 3), 'enter');
  assert.equal(hintKeyAt('h/l q:back ?:help ', 0), null);
  assert.equal(hintKeyAt('p:show photos q:back ', 1), 'p');
  assert.equal(hintKeyAt('p:show photos q:back ', 8), null); // "photos" 는 설명
});

test('키 나누기: 방향키·Esc·마우스 휠·여러 키 한꺼번에', () => {
  assert.deepEqual(parseKeys('jk'), ['j', 'k']);
  assert.deepEqual(parseKeys('\x1b[A\x1b[B\x1bOC'), ['up', 'down', 'right']);
  assert.deepEqual(parseKeys('\x1b'), ['esc']);
  assert.deepEqual(parseKeys('\t\x1b[Z]['), ['tab', 'shift-tab', ']', '[']);
  assert.deepEqual(parseKeys('\x1b[<65;10;5M\x1b[<64;10;5M'), ['wheeldown', 'wheelup']);
  assert.deepEqual(parseKeys('\r\x03\x04\x15\x07 '), ['enter', 'ctrl-c', 'ctrl-d', 'ctrl-u', 'ctrl-g', 'space']);
});

const t = (id: string, minutes: number, retweetedBy?: string): Tweet => ({
  id,
  author: { screenName: 'a', name: 'A' },
  text: id,
  createdAt: new Date(2026, 10, 27, 10, minutes),
  mediaCount: 0,
  media: [],
  metrics: { replies: 0, retweets: 0, quotes: 0, likes: 0, bookmarks: 0 },
  liked: false,
  retweetedBy,
});

test('타임라인: 최신이 위, 중복 제외, 새 트윗이 위에 들어와도 선택은 같은 트윗', () => {
  const tl = new Timeline();
  assert.equal(tl.add([t('1', 1), t('3', 3), t('2', 2)]), 3);
  assert.deepEqual(tl.tweets.map((x) => x.id), ['3', '2', '1']);
  tl.move(1);
  assert.equal(tl.current?.id, '2');
  assert.equal(tl.add([t('2', 2), t('5', 5), t('4', 4)]), 2); // 새로고침으로 최신 트윗이 위에 추가
  assert.equal(tl.current?.id, '2');
  assert.equal(tl.add([t('2', 2, 'bob')]), 1); // 같은 트윗의 리트윗은 따로
  tl.move(100);
  assert.ok(tl.atEnd);
  tl.move(-100);
  assert.equal(tl.selected, 0);
});

test('이미지: 비율 유지하며 칸에 맞추기, CDN 형식 파라미터', () => {
  assert.deepEqual(fitCells(800, 400, 100, 50), { cols: 100, rows: 25 });
  assert.deepEqual(fitCells(400, 800, 100, 50), { cols: 50, rows: 50 }); // 칸은 세로가 가로의 2배
  assert.deepEqual(fitCells(undefined, undefined, 80, 20), { cols: 80, rows: 20 });
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/media/AbC.jpg' }, 'kitty'), 'https://pbs.twimg.com/media/AbC?format=png&name=medium');
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/media/AbC.jpg' }, 'iterm'), 'https://pbs.twimg.com/media/AbC?format=jpg&name=medium');
  assert.equal(imageUrl({ url: 'https://pbs.twimg.com/amplify_video_thumb/1/img/x.jpg' }, 'iterm', '240x240'), 'https://pbs.twimg.com/amplify_video_thumb/1/img/x?format=jpg&name=240x240');
  assert.deepEqual(fitCells(720, 1280, 24, 8), { cols: 9, rows: 8 }); // 세로 동영상 썸네일
});

test('검색: 본문·작성자·인용, 대소문자·장식 유니코드 무시, 끝에서 처음으로 이어서', () => {
  const tweets = [t('1', 3), t('2', 2), t('3', 1)];
  tweets[0] = { ...tweets[0]!, text: 'Deploy 끝' };
  tweets[1] = { ...tweets[1]!, author: { screenName: 'Bob', name: '밥' } };
  tweets[2] = { ...tweets[2]!, text: '𝐃𝐄𝐏𝐋𝐎𝐘 again', quoted: { id: 'q', screenName: 'carol', name: 'C', text: '인용', media: [] } };
  assert.ok(matches(tweets[0]!, 'deploy'));
  assert.ok(matches(tweets[1]!, '@bob') && matches(tweets[1]!, '밥'));
  assert.ok(matches(tweets[2]!, 'deploy') && matches(tweets[2]!, '인용') && matches(tweets[2]!, 'carol'));
  assert.equal(matches(tweets[0]!, ''), false);

  assert.deepEqual(findMatch(tweets, 'deploy', 0, 1, true), { index: 0, wrapped: false }); // 새 검색은 지금 위치부터
  assert.deepEqual(findMatch(tweets, 'deploy', 0, 1), { index: 2, wrapped: false }); // n
  assert.deepEqual(findMatch(tweets, 'deploy', 2, 1), { index: 0, wrapped: true }); // 끝 → 처음
  assert.deepEqual(findMatch(tweets, 'deploy', 0, -1), { index: 2, wrapped: true }); // N: 처음 → 끝
  assert.equal(findMatch(tweets, 'nothing', 0, 1), null);
  assert.deepEqual(matchPosition(tweets, 'deploy', 2), { nth: 2, total: 2 });
});

test('검색 일치 표시: 대소문자 무시, 여러 번', () => {
  const mark = (s: string) => `[${s}]`;
  assert.equal(highlight('Deploy and deploy', 'deploy', mark), '[Deploy] and [deploy]');
  assert.equal(highlight('없음', 'x', mark), '없음');
  assert.equal(highlight('abc', '', mark), 'abc');
});

test('자리 비움 시간 설정: 기본 60초, 0 이면 끔, 잘못된 값은 기본', () => {
  assert.equal(idleSeconds({}), 60);
  assert.equal(idleSeconds({ TL_IDLE_SECONDS: '0' }), 0);
  assert.equal(idleSeconds({ TL_IDLE_SECONDS: '30' }), 30);
  assert.equal(idleSeconds({ TL_IDLE_SECONDS: 'abc' }), 60);
  assert.equal(idleSeconds({ TL_IDLE_SECONDS: '-5' }), 60);
});

test('도움말: man 페이지 모양, 모든 섹션, 터미널 폭 안에 들어감', () => {
  for (const width of [60, 100]) {
    const { lines, sections } = helpView(width);
    assert.match(lines[0]!, /^FEED-WORKER\(1\) +General Commands Manual +FEED-WORKER\(1\)$/);
    assert.deepEqual(Object.keys(sections).sort(), HELP.map((s) => s.id).sort());
    for (const s of HELP) assert.ok(lines[sections[s.id]!]!.includes(s.title));
    assert.ok(lines.every((l) => displayWidth(l) <= width), lines.find((l) => displayWidth(l) > width));
  }
});

test('첫 실행 안내: 폭에 맞춰 접고, 위험·읽기 전용·키를 담는다', () => {
  for (const width of [40, 80, 160]) {
    const lines = welcomeView(width);
    for (const l of lines) assert.ok(displayWidth(l) <= width, `${width}: ${l}`);
    const text = lines.join('\n');
    for (const title of ['RISK', 'READ ONLY', 'KEYS']) assert.ok(lines.includes(title), title);
    assert.match(text, /locked/);
    assert.match(text, /Enter to continue/);
  }
});

test('첫 실행 안내: 확인하면 기록이 남고, 폴더가 없어도 만든다', () => {
  const dir = join(mkdtempSync(join(tmpdir(), 'lurkx-')), 'nested');
  assert.equal(welcomeSeen(dir), false);
  markWelcomeSeen(dir);
  assert.equal(welcomeSeen(dir), true);
  rmSync(dir, { recursive: true });
});

test('데이터 폴더: 옛 폴더만 있으면 옮기고, 새 폴더가 있거나 직접 지정했으면 그대로', () => {
  const root = mkdtempSync(join(tmpdir(), 'lurkx-'));
  const from = join(root, 'tl');
  const to = join(root, 'lurkx');
  const profile = join(from, 'chrome-profile');
  mkdirSync(profile, { recursive: true });
  writeFileSync(join(from, 'welcome-seen'), 'x');

  assert.equal(migrateDataDir(from, to, { TL_PROFILE_DIR: '/elsewhere' }), false);
  // 비정상 종료로 남은 잠금(없는 pid)은 무시하고 옮긴다
  symlinkSync('host-2147483646', join(profile, 'SingletonLock'));
  assert.equal(migrateDataDir(from, to, {}), true);
  assert.ok(existsSync(join(to, 'welcome-seen')) && existsSync(join(to, 'chrome-profile')));
  assert.equal(existsSync(from), false);
  assert.equal(migrateDataDir(from, to, {}), false); // 이미 옮김
  rmSync(root, { recursive: true });
});

test('데이터 폴더: 옛 프로필을 Chrome 이 쓰는 중이면 빈 새 폴더로 시작하지 않고 멈춘다', () => {
  const root = mkdtempSync(join(tmpdir(), 'lurkx-'));
  const from = join(root, 'tl');
  const to = join(root, 'lurkx');
  mkdirSync(join(from, 'chrome-profile'), { recursive: true });
  symlinkSync(`host-${process.pid}`, join(from, 'chrome-profile', 'SingletonLock')); // 살아 있는 pid
  assert.throws(() => migrateDataDir(from, to, {}), OldDataDirInUseError);
  assert.equal(existsSync(to), false);
  assert.ok(existsSync(from));
  rmSync(root, { recursive: true });
});
