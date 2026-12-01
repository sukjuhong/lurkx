#!/bin/sh
# lurkx installer for macOS.
#
#   curl -fsSL https://raw.githubusercontent.com/sukjuhong/lurkx/main/install.sh | sh
#
# 1. Downloads the executable for this Mac from GitHub Releases, checks its SHA-256,
#    and puts it in ~/.local/bin/lurkx.
# 2. Creates ~/Applications/lurkx.app, a thin launcher that opens lurkx in Terminal,
#    so it can be started by double-clicking. The app holds no copy of lurkx, so
#    updating the executable also updates what the app runs.
#
# Files downloaded with curl are not quarantined, so Gatekeeper does not block them,
# and the app is created on this Mac, so it is not quarantined either.
#
# Options (environment variables):
#   LURKX_BINARY=path    install this local executable instead of downloading (e.g. dist/lurkx)
#   LURKX_BIN_DIR=dir    where to put the executable   (default: ~/.local/bin)
#   LURKX_APP_DIR=dir    where to create the app       (default: ~/Applications)
#   LURKX_APP_NAME=name  app name shown in Finder      (default: lurkx)
#   LURKX_RELEASES_URL=url  releases to download from (default: https://github.com/sukjuhong/lurkx/releases)
#
# Uninstall (your login session in ~/.local/share/lurkx is kept):
#   curl -fsSL https://raw.githubusercontent.com/sukjuhong/lurkx/main/install.sh | sh -s -- --uninstall
set -eu

RELEASES_URL=${LURKX_RELEASES_URL:-https://github.com/sukjuhong/lurkx/releases}
BUNDLE_ID=io.github.sukjuhong.lurkx
BIN_DIR=${LURKX_BIN_DIR:-$HOME/.local/bin}
APP_DIR=${LURKX_APP_DIR:-$HOME/Applications}
APP_NAME=${LURKX_APP_NAME:-lurkx}
BIN=$BIN_DIR/lurkx
APP=$APP_DIR/$APP_NAME.app

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || die 'lurkx supports macOS only'
case $BIN$APP in *"'"*) die 'install paths must not contain a single quote' ;; esac

# Only remove an app that this script created
is_our_app() {
  [ -f "$1/Contents/Info.plist" ] &&
    [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null)" = "$BUNDLE_ID" ]
}

if [ "${1:-}" = --uninstall ]; then
  [ -f "$BIN" ] && rm -f "$BIN" && say "removed $BIN"
  if [ -d "$APP" ]; then
    is_our_app "$APP" || die "$APP was not created by this installer; leaving it alone"
    rm -rf "$APP" && say "removed $APP"
  fi
  say "kept your login session in ${TL_DATA_DIR:-$HOME/.local/share/lurkx} (delete it to log out)"
  exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# ── 1. executable ──────────────────────────────────────────────────
if [ -n "${LURKX_BINARY:-}" ]; then
  [ -f "$LURKX_BINARY" ] || die "not found: $LURKX_BINARY"
  cp "$LURKX_BINARY" "$tmp/lurkx"
  say "installing $LURKX_BINARY"
else
  case $(uname -m) in
    arm64) target=aarch64-apple-darwin ;;
    x86_64) target=x86_64-apple-darwin ;;
    *) die "unsupported CPU: $(uname -m)" ;;
  esac
  url=$RELEASES_URL/latest/download/lurkx-$target
  say "downloading $url"
  curl -fL --progress-bar -o "$tmp/lurkx" "$url" || die 'download failed (is there a release yet?)'
  curl -fsSL -o "$tmp/lurkx.sha256" "$url.sha256" || die 'checksum download failed'
  expected=$(awk '{print $1}' "$tmp/lurkx.sha256")
  actual=$(shasum -a 256 "$tmp/lurkx" | awk '{print $1}')
  [ "$expected" = "$actual" ] || die "checksum mismatch (expected $expected, got $actual)"
fi
chmod +x "$tmp/lurkx"

mkdir -p "$BIN_DIR"
# Copy next to the target, then rename: a running lurkx is never left half-written
cp "$tmp/lurkx" "$BIN.new"
mv -f "$BIN.new" "$BIN"
say "installed $BIN"

# ── 2. launcher app ────────────────────────────────────────────────
if [ -e "$APP" ] && ! is_our_app "$APP"; then
  die "$APP already exists and was not created by this installer"
fi
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"

cat >"$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleExecutable</key><string>launch</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <!-- Opens Terminal and quits right away; no Dock icon of its own -->
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

# open -a Terminal instead of AppleScript: no "automation" permission prompt
cat >"$APP/Contents/MacOS/launch" <<LAUNCH
#!/bin/sh
bin='$BIN'
if [ ! -x "\$bin" ]; then
  osascript -e 'display alert "lurkx is not installed" message "'"\$bin"' was not found. Run the install script again."' >/dev/null
  exit 1
fi
exec open -a Terminal "\$bin"
LAUNCH
chmod +x "$APP/Contents/MacOS/launch"

# Let Finder, Launchpad and Spotlight notice the new app
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
[ -x "$lsregister" ] && "$lsregister" -f "$APP" >/dev/null 2>&1 || true
say "created $APP"

say ''
say "done. double-click $APP_NAME in $APP_DIR (or Launchpad), or run: lurkx"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) say "note: $BIN_DIR is not in your PATH. to run lurkx from a terminal, add this to ~/.zshrc:"
     say "  export PATH=\"$BIN_DIR:\$PATH\"" ;;
esac
