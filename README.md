# lurkx

**Read your X (Twitter) timeline in the terminal, disguised as boring application logs.**

```
2026-11-27 10:31:02.114 INFO  [feed-worker] @alice media=1
    what should I get for lunch
2026-11-27 10:31:40.551 INFO  [feed-worker] @bob via=@carol
    deploy done
    heading home
    > @dave: quoted tweets are shortened to one line
```

lurkx opens x.com in a minimized Google Chrome, reads the responses the page receives on its own, and draws your timeline as log lines. No colors, no notifications, and a boss key that swaps everything for a fake server log.

> [!WARNING]
> lurkx is an unofficial tool and is not affiliated with X Corp. Reading x.com through an automated browser is a gray area under the X terms of service, and **the risk of your account being locked is low but not zero.** Use it at your own risk.

## Features

- **Looks like logs**: tweets become `INFO [feed-worker]` lines. Only dim, bold and reverse video, never colors
- **Boss key**: `b` / `Esc` switches any screen to a fake log of API requests, SQL and scheduler jobs. It also kicks in after 60 seconds idle
- **Read-only**: never likes, follows, posts or sends messages
- **Gentle on x.com**: requests are sent by the real page only when you act, one at a time, at least 1.5 seconds apart
- **Keyboard or mouse**: vim-like keys, or click to select and double-click to open
- **Full reading flow**: For you / Following tabs, detail view with replies and threads, someone's profile posts, search in loaded tweets
- **Images in the terminal**: previews and full-size photos in iTerm2, WezTerm, kitty and Ghostty
- **Proper text width**: wraps CJK and emoji as two columns and turns decorative Unicode like `𝐁𝐎𝐋𝐃` into plain letters
- **Pipe friendly**: when piped, streams plain log lines instead of drawing a screen

## Requirements

- macOS (Apple Silicon or Intel)
- [Google Chrome](https://www.google.com/chrome/) installed in `/Applications`
- An X account
- To run from source: Node.js 23.6 or later

Windows and Linux are not supported yet. See [#20](https://github.com/sukjuhong/lurkx/issues/20) for what a Windows version would need.

## Install

### Install script

Paste this into Terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/sukjuhong/lurkx/main/install.sh | sh
```

It does two things, and nothing else:

1. Downloads the executable for your Mac (Apple Silicon or Intel), checks its SHA-256, and puts it in `~/.local/bin/lurkx`. Node.js is not needed.
2. Creates `~/Applications/lurkx.app`. Double-click it in Finder or Launchpad and lurkx opens in a Terminal window. The app is only a launcher for `~/.local/bin/lurkx`, so it always runs the installed version.

Why a script instead of a downloadable app: macOS blocks apps downloaded from the internet unless they are signed and notarized by Apple. Files downloaded with `curl` and apps created on your own Mac are not affected, so nothing has to be allowed in System Settings.

Options are environment variables, for example `curl -fsSL … | LURKX_APP_NAME=worker sh`:

| Variable | Default | Description |
|---|---|---|
| `LURKX_APP_NAME` | `lurkx` | Name of the app in Finder and Launchpad |
| `LURKX_APP_DIR` | `~/Applications` | Where to create the app |
| `LURKX_BIN_DIR` | `~/.local/bin` | Where to put the executable |
| `LURKX_BINARY` | | Install a local executable instead of downloading one |
| `LURKX_RELEASES_URL` | `https://github.com/sukjuhong/lurkx/releases` | Download from another releases page, e.g. a fork |

To uninstall (your login session in `~/.local/share/lurkx` is kept; delete it to log out):

```bash
curl -fsSL https://raw.githubusercontent.com/sukjuhong/lurkx/main/install.sh | sh -s -- --uninstall
```

### Update

```bash
lurkx update
```

Downloads the latest release from [GitHub Releases](https://github.com/sukjuhong/lurkx/releases), checks its SHA-256, and replaces the installed executable. The app picks up the new version by itself, and your login session is kept. lurkx never checks for updates on its own; it only contacts GitHub when you run this command. Running the install script again also updates.

### From source

```bash
git clone https://github.com/sukjuhong/lurkx.git
cd lurkx
npm install
npm run tl
```

To get the double-clickable app from source, build the executable and install it. Building needs [Rust](https://rustup.rs); running it does not.

```bash
npm run build:bin                              # dist/lurkx (for this Mac's CPU)
TARGET=x86_64-apple-darwin npm run build:bin   # dist/lurkx-x86_64-apple-darwin (Intel Mac)
LURKX_BINARY=dist/lurkx sh install.sh          # install it with the app
```

## Quick start

1. Double-click **lurkx** in Launchpad (or run `lurkx`, or `npm run tl` from source).
2. Read the one-time intro page and press `Enter`.
3. If you are not logged in, a Chrome window opens. Log in to x.com, and once the home timeline shows, **quit Chrome with Cmd+Q** (closing the window is not enough).
4. The feed starts right away. Press `?` on any screen for help.

Your login stays in a dedicated Chrome profile, separate from your everyday Chrome. To switch accounts, run `npm run tl -- login`.

## Usage

```
lurkx              watch the timeline (npm run tl)
lurkx login        open the login window only, e.g. to switch accounts
lurkx --show       keep the Chrome window open instead of minimized (debugging)
lurkx --bridge     extension mode: read from the x.com tab in your everyday Chrome
lurkx --dump       save raw responses to .dump/ (for fixing the parser)
lurkx --demo       try it with made-up tweets, without Chrome or x.com (npm run dev)
lurkx --oneline    when piped, put each tweet on one line
lurkx --version    print the version
lurkx update       update the installed executable to the latest release
```

From source, pass options after `--`, for example `npm run tl -- --show`.

When the output is piped (`npm run tl | tee feed.log`), lurkx does not draw a screen and streams log lines instead.

## Keys

Press `?` anywhere for the full list, shown as a man page. The key list lives in [`src/cli/help.ts`](src/cli/help.ts).

### List

| Key | Action |
|---|---|
| `j` / `k`, `↓` / `↑`, mouse wheel | Next / previous tweet. `j` at the bottom loads older tweets |
| `Ctrl+d` / `Ctrl+u` | Move 5 tweets down / up |
| `g` / `G` | First / last tweet |
| `Enter` / `l` | Open detail |
| `f` | Switch For you ↔ Following. Each tab keeps its own list and selection |
| `m` | Load more older tweets |
| `r` | Refresh. New tweets are added on top and the selection stays |
| `o` | Open the selected tweet in the browser |
| `/`, then `n` / `N` | Search loaded tweets, then next / previous match |
| `@` | Open someone's posts: type an id, then `Enter` |
| `q` | Quit (back to home when viewing someone's posts) |

### Detail

| Key | Action |
|---|---|
| `j` / `k`, `Ctrl+d` / `Ctrl+u`, `g` / `G` | Scroll |
| `]` / `[`, `Tab` / `Shift+Tab` | Select a reply or an `in_reply_to` tweet |
| `Enter` | Open the selected tweet (follow the thread) |
| `u` | Open the author's posts |
| `p` | Show / hide previews under attachments |
| `P` | View attached photos full size |
| `o` | Open in the browser (the selected tweet, if any) |
| `q` / `h` / `Backspace` | Back one step. Scroll and selection are restored |

### Photos

| Key | Action |
|---|---|
| `h` / `l` | Previous / next |
| `o` | Open in the browser (plays videos) |
| `q` | Back to detail |

### Anywhere

| Key | Action |
|---|---|
| `b` / `Esc` | Boss key: fake server log ↔ back. On the input line (`/`, `@`) only `Esc` works, because `b` is typed as a letter |
| Click | Select a tweet or reply. Click it again (or double-click) to open it |
| Click a hint | Hints in the status bar such as `q:back` or `?:help` work as keys. `‹ back` at the bottom left goes back wherever there is somewhere to go back to |
| Mouse back button | Back, like `q`, if your mouse has one and your terminal passes it on. Does nothing on the home list, so it never quits. Right-click is not used, because most terminals show their own menu |
| `?` | Help (`q` or `?` to close) |
| `Ctrl+c` | Quit |

### Details

- **Detail view** shows a tweet as an expanded log event in `key value` form: author, time, URL, metrics, full text, attachments, the quoted tweet, `replies:`, and the conversation above it as `in_reply_to:`. Replies are loaded by a second tab of the hidden Chrome and remembered once loaded.
- **Search** (`/`) looks at the text, author and quoted tweet of tweets already loaded in the current tab, ignoring case, and underlines matches. It sends no request, so load more with `m` to search further back. Cancel with `Backspace` on an empty line or `Ctrl+g`; clear the underline with `/` then `Enter`.
- **Someone's posts** (`@id` in the list, or `u` in detail) open in a separate tab of the hidden Chrome, so the home and detail tabs keep their position. Private and nonexistent accounts show only a notice.
- **Previews** are small (240px). They are drawn once scrolling pauses, and only when fully on screen.
- **Selecting text**: mouse clicks and the wheel are captured, so hold `Shift` (`Option` in iTerm2) while dragging.

## Configuration

| Environment variable | Default | Description |
|---|---|---|
| `TL_IDLE_SECONDS` | `60` | Switch to the boss screen after this many idle seconds. `0` turns it off |
| `TL_IMAGE` | auto | Image protocol: `iterm`, `kitty` or `none` |
| `TL_DATA_DIR` | `~/.local/share/lurkx` | Where lurkx keeps its files |
| `TL_PROFILE_DIR` | `$TL_DATA_DIR/chrome-profile` | The dedicated Chrome profile that holds the login session |
| `TL_CHROME_PATH` | `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome` | Chrome used by `login` |

Files in the data folder:

- `chrome-profile/`: the login session. Delete it to log out
- `welcome-seen`: written when you confirm the intro page. Delete it to see the intro again

If `~/.local/share/tl/` from the old name exists, lurkx moves it to `~/.local/share/lurkx/` on the next run, so you stay logged in.

## How it works

lurkx never calls the X API and never imitates a browser. **It only reads the responses that a real Chrome page received on its own.**

```
[default]   minimized Chrome started by lurkx ──(the page sends its own requests)──▶ watch responses ──▶ parse → log lines
[extension] the x.com tab in your everyday Chrome ──▶ extension copies responses ──POST 127.0.0.1:7878──▶ parse → log lines
```

Design choices:

- **No headless mode.** x.com blocks `HeadlessChrome` from the first page. lurkx starts a normal Chrome and minimizes the window instead of faking the user agent.
- **No forged requests.** Loading more, refreshing and opening details are done by scrolling, clicking and navigating the page, the way a person would.
- **Login uses plain Chrome.** Google account login rejects automated browsers, so `login` starts Chrome without Playwright on the same dedicated profile. For the same reason Playwright's `--use-mock-keychain` flag is removed, so both launch modes read cookies through the same macOS keychain.
- **Only the screen is disguised.** Your connection to x.com is still visible on the network.

While running you will see an extra Chrome icon in the Dock, and the window shows briefly at startup before it is minimized.

### Extension mode

Instead of a separate Chrome, read from the x.com tab you already have open. This mode only streams log lines; keys and the detail view are available in default mode.

```bash
npm run build:ext          # builds extension/dist
npm run tl -- --bridge     # starts the bridge on 127.0.0.1:7878
```

1. In Chrome, open `chrome://extensions`, turn on **Developer mode**, click **Load unpacked** and select the `extension/` folder.
2. Open (or reload) an x.com tab and scroll the home timeline.

## Troubleshooting

**Tweets are missing or look wrong.** The x.com response format is not a public spec and changes from time to time. Run with `--dump` to save raw responses to `.dump/` and compare them with [`src/cli/parse.ts`](src/cli/parse.ts). `.dump/` contains your timeline and account information, so **never commit or share it** (it is in `.gitignore`).

**The login window keeps coming back.** Make sure you quit Chrome with Cmd+Q after the home timeline shows. Closing the window leaves Chrome running.

**Images do not show.** Only iTerm2, WezTerm and Orca (iTerm protocol) and kitty and Ghostty (kitty protocol) can draw images. If detection is wrong, set `TL_IMAGE`.

## Development

```bash
npm run dev          # run the TUI with made-up tweets: no Chrome, no x.com, no login
npm test             # parser, rendering, key and list tests (synthetic fixtures)
npm run typecheck
```

`npm run dev` (`--demo`) replaces the browser with a fake one that answers with synthetic responses shaped like x.com's, so the real parser and screens run unchanged. Loading more, refreshing, switching tabs, detail with replies and `@id` all work, with a short delay like real requests. It never touches your login profile or the intro record. The made-up users and tweets live in [`src/cli/demo.ts`](src/cli/demo.ts); `@` works for the people listed there.

`.ts` files run directly with Node.js type stripping, so there is no build step during development. Only the extension needs `npm run build:ext`.

Project layout:

| Path | What |
|---|---|
| `src/cli/main.ts` | Entry point and command-line options |
| `src/cli/browser.ts` | Default mode: starts and drives the minimized Chrome through Playwright |
| `src/cli/tui.ts` | Terminal screens: list, detail, photos, help, boss key |
| `src/cli/parse.ts` | Turns x.com responses into tweets |
| `src/cli/render.ts`, `width.ts` | Log-line rendering and display-width wrapping |
| `src/cli/help.ts`, `welcome.ts` | Help and intro pages |
| `src/cli/demo.ts` | Development mode: synthetic timeline and fake browser |
| `src/cli/bridge.ts`, `extension/` | Extension mode |
| `rust/` | Rust port of the CLI (#27). The released executable is built from here |
| `scripts/build-bin.sh` | Builds the single executable |
| `install.sh` | Installs the executable and the launcher app |
| `src/cli/update.ts` | `lurkx update` |
| `.github/workflows/release.yml` | Builds and publishes a release when a version tag is pushed |

The single executable is built from the Rust port in `rust/` (about 2MB). It talks to Chrome through the DevTools Protocol over a pipe instead of Playwright, using the same Chrome switches Playwright used. No browser is bundled. The compiler version is pinned in `rust/rust-toolchain.toml`. In `rust/`, run `cargo test`, `cargo run -- --demo`, and `cargo run --example browser-check` (drives a real Chrome against a local fake x.com, never the real one).

### Releasing

1. Set the new version in `rust/Cargo.toml`, `package.json` (`npm version 1.2.3 --no-git-tag-version`) and `src/cli/version.ts`. A test checks that the last two match.
2. Commit, then push a tag: `git tag v1.2.3 && git push origin v1.2.3`.
3. [`.github/workflows/release.yml`](.github/workflows/release.yml) checks that the tag matches `rust/Cargo.toml` and `package.json`, runs the tests, builds both executables with their `.sha256` files, and publishes the GitHub Release. `install.sh` and `lurkx update` download from there.

## Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/sukjuhong/lurkx/issues). Please keep these principles in mind:

- **Read-only.** No likes, follows, posts or any other write action.
- **Let the page make the requests.** Scroll, click and navigate; never build or forge requests, and no detection evasion such as user-agent spoofing or stealth plugins.
- **Human speed.** Actions that send requests run one at a time, at least 1.5 seconds apart.
- **Stay unremarkable.** Monochrome only (dim, bold, reverse). No colors, notifications or sounds.
- **Never attach `.dump/` files** to issues or pull requests. They contain real timelines and account information.

Most screen work can be done with `npm run dev`, without logging in. Before opening a pull request, run `npm run typecheck && npm test`.

## License

[MIT](LICENSE)
