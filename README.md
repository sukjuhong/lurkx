# tailx

x.com 홈 타임라인을 평범한 애플리케이션 로그처럼 터미널에 보여준다.

```
2026-11-27 10:31:02.114 INFO  [feed-worker] @alice media=1
    오늘 점심 뭐 먹지
2026-11-27 10:31:40.551 INFO  [feed-worker] @bob via=@carol
    배포 끝
    퇴근
    > @dave: 인용된 트윗은 한 줄로 짧게
```

헤더는 흐리게, 작성자는 굵게 표시하고 색은 쓰지 않는다. 본문은 터미널 폭에 맞춰 줄바꿈한다(한글·이모지 2칸 계산).
`𝐁𝐎𝐋𝐃` 같은 장식용 유니코드는 일반 글자로 바꾼다. 트윗 하나를 한 줄로 보려면 `--oneline`.

## 동작 방식

API를 직접 호출하거나 브라우저를 흉내 내지 않는다. **진짜 Chrome의 x.com 페이지가 스스로 받은 응답을 읽어 올 뿐**이다. 데이터를 받는 경로는 두 가지다.

```
[기본] tl 이 띄운 최소화된 Chrome ──(페이지가 직접 요청/응답)──▶ 응답 관찰 ──▶ 파싱 → 로그 출력
[확장] 평소 쓰는 Chrome 의 x.com 탭 ──▶ 확장: 응답 복사 ──POST 127.0.0.1:7878──▶ 파싱 → 로그 출력
```

- `src/cli/browser.ts`: 기본 모드. Playwright로 설치된 Google Chrome을 띄우고 창을 최소화한다
  - headless는 쓰지 않는다. x.com이 `HeadlessChrome`을 첫 페이지부터 차단하기 때문이고, UA 위조로 우회하지 않는다
- `src/cli/bridge.ts` + `extension/`: 확장 모드
- `src/cli/feed.ts`, `parse.ts`, `render.ts`, `width.ts`: 공통 파싱·중복 제거·로그 렌더링·줄바꿈

## 사용법 (기본 모드)

```bash
npm install
npm run tl -- login      # 처음 한 번: 뜬 Chrome 창에서 로그인한 뒤 Cmd+Q 로 종료
npm run tl               # 최소화된 Chrome 으로 타임라인 보기
```

| 키 | 동작 |
|---|---|
| `m` / `j` / `space` | 이전 트윗 더 불러오기 (다음 페이지가 올 때까지 휠로 조금씩 스크롤, 결과를 한 줄로 표시) |
| `r` | 새로고침 (새 트윗) |
| `b` / `Esc` | 보스 키: 가짜 서버 로그 화면 ↔ 원래 화면 |
| `q` / `Ctrl+C` | 종료 |

키를 연타해도 1.5초에 한 번만 동작한다(사람 속도 이상으로 요청하지 않도록).

**보스 키**를 누르면 터미널 대체 화면(`less`·`vim` 이 쓰는 화면)으로 넘어가 API 요청·SQL·스케줄러 로그처럼 보이는 가짜 로그가 계속 흘러간다.
원래 화면의 스크롤백은 건드리지 않으므로 가짜 화면에서 위로 스크롤해도 트윗은 보이지 않는다.
가짜 화면에서는 `b`/`Esc`/`Ctrl+C` 외의 키를 모두 무시하고, 그동안 들어온 트윗은 원래 화면으로 돌아올 때 한꺼번에 출력한다.

- 로그인 세션은 `~/.local/share/tl/chrome-profile` 에 저장된다(`TL_PROFILE_DIR` 로 변경 가능). 평소 쓰는 Chrome 프로필과는 분리되어 있다
- 실행 중에는 Dock에 Chrome 아이콘이 하나 더 생기고, 시작할 때 창이 잠깐 보였다가 최소화된다
- 창을 최소화하지 않고 보려면 `npm run tl -- --show`
- `login` 은 Playwright 없이 일반 Chrome 을 같은 전용 프로필로 띄운다. Google 계정 로그인이 자동화된 브라우저를 거부하기 때문이다
- 같은 이유로 Playwright 기본 플래그 `--use-mock-keychain` 을 빼서, 두 실행 방식이 같은 macOS 키체인으로 쿠키를 암호화·복호화하게 했다

## 확장 모드

```bash
npm run build:ext                # extension/dist 생성
npm run tl -- --bridge           # 브리지 시작 (127.0.0.1:7878)
```

1. Chrome → `chrome://extensions` → 개발자 모드 켜기 → **압축해제된 확장 프로그램 로드** → `extension/` 폴더 선택
2. x.com 탭을 열고(이미 열려 있었다면 새로고침) 홈에서 스크롤하면 터미널에 출력된다
3. 확장 코드를 고친 뒤에는 `npm run build:ext` → 확장 새로고침 → x.com 탭 새로고침

## 파서가 안 맞을 때

x.com 응답 구조는 공개 스펙이 아니라 바뀔 수 있다. `--dump` 를 붙이면 원본 응답을 `.dump/` 에 저장하니 비교해서 맞춘다.
`.dump/` 에는 타임라인과 계정 정보가 들어 있으므로 **커밋하거나 공유하지 않는다** (`.gitignore` 처리됨).

## 개발

```bash
npm test          # 파서 테스트 (합성 fixture)
npm run typecheck
```

Node 23.6+ 의 TypeScript 타입 제거 기능으로 `.ts` 를 바로 실행한다. 별도 빌드 단계는 확장에만 있다.

## 주의

- 요청은 진짜 페이지가 보내지만 자동화 도구라는 점에서 X 약관상 회색지대다. 잠김 위험이 0은 아니다.
- 화면만 위장할 뿐 네트워크상 x.com 접속은 그대로 보인다.
