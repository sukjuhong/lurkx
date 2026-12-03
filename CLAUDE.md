# lurkx 작업 규칙

## 작업 관리: GitHub 이슈

- 할 일은 모두 [이슈](https://github.com/sukjuhong/lurkx/issues)로 관리한다. 새 아이디어·버그·확인할 것이 생기면 먼저 이슈를 만들고 작업한다.
- `gh` 는 이 레포에서 **개인 계정**으로 쓴다. 기본 계정이 다를 수 있으므로 토큰을 지정한다:
  `GH_TOKEN=$(gh auth token -u sukjuhong) gh issue list -R sukjuhong/lurkx`
- 다음에 할 묶음은 마일스톤으로 모은다 (예: `v0.2 읽기 편의·위장 강화`). 마일스톤이 없는 이슈는 백로그.
- `v1.0 누구나 쓰기` 를 마치면 `package.json` 버전을 1.0.0 으로 올리고 GitHub Releases 로 배포한다 (#21).
- 하지 않기로 한 것은 이유를 적고 `not-planned` 라벨 + "not planned" 로 닫아 결정을 남긴다 (예: #13 쓰기 동작).

### 라벨

| 라벨 | 뜻 |
|---|---|
| `type:feature` / `type:bug` / `type:chore` | 종류 (하나만) |
| `area:tui` / `area:browser` / `area:parser` / `area:stealth` / `area:image` / `area:release` | 영역 (여러 개 가능). `area:release` 는 설치·실행 파일·배포 |
| `priority:high` / `priority:medium` / `priority:low` | 우선순위 |
| `x-requests` | x.com 으로 나가는 요청이 늘어남 → 잠김 위험 검토 필요 |
| `needs-verify` | 실제 x.com 에서 확인해야 닫을 수 있음 (로그인한 계정으로만 확인 가능) |
| `not-planned` | 하지 않기로 결정 |

## 진행 방식

1. 이슈를 고른다: 열린 마일스톤의 `priority:high` 부터.
2. `main` 에서 바로 작업한다 (혼자 쓰는 레포). 큰 작업이면 `<이슈번호>-<짧은-이름>` 브랜치 + PR.
3. 커밋 메시지는 `feat:` / `fix:` / `chore:` + 한국어 요약, 본문에 `Closes #N` (부분 진행이면 `Refs #N`).
4. 실제 x.com 에서 확인하지 못한 기능은 커밋해도 이슈에 `needs-verify` 를 붙이고, 확인 후 닫는다.
5. 커밋·push 는 요청이 있을 때만 한다.

## 원칙

- **읽기 전용.** 좋아요·팔로우·작성 같은 쓰기 동작은 하지 않는다.
- x.com 요청은 페이지가 스스로 보내게 한다(스크롤·클릭·페이지 이동). 요청을 직접 만들거나 위조하지 않고, 탐지 우회(헤드리스 UA 위조, stealth 처리)는 하지 않는다.
- 요청이 나가는 동작은 하나씩, 최소 1.5초 간격 (`rust/src/app.rs` 의 `enqueue`).
- 화면은 무채색(흐리게·굵게·반전만). 눈에 띄는 색·알림·소리를 쓰지 않는다.
- `.dump/`(실제 타임라인·계정 정보)는 커밋하거나 이슈에 올리지 않는다.

## 검증

CLI 는 `rust/` 의 Rust 크레이트다. 그 폴더에서:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

- `cargo test` 에는 실제 실행 파일을 pty 에서 `--demo` 로 띄워 키·클릭을 넣고 화면을 확인하는 테스트(`tests/tui.rs`)가 들어 있다
- 브라우저 연결은 `cargo run --example browser-check` 로 x.com 흉내 로컬 서버 + 실제 Chrome(임시 프로필)에서 확인한다. 실제 x.com 에는 닿지 않는다
