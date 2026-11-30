#!/bin/sh
# Node·npm 없이 도는 lurkx 실행 파일 하나를 만든다 (deno compile). 빌드할 때만 deno 가 필요하다.
#   npm run build:bin                              → dist/lurkx (이 Mac 의 CPU 용)
#   TARGET=x86_64-apple-darwin npm run build:bin   → dist/lurkx-x86_64-apple-darwin (Intel Mac)
#   TARGET=aarch64-apple-darwin npm run build:bin  → dist/lurkx-aarch64-apple-darwin (Apple Silicon)
# 실행 파일에는 실행에 필요한 것(src + playwright-core)만 넣는다. 브라우저는 설치된 Google Chrome 을 쓴다.
set -eu
cd "$(dirname "$0")/.."
command -v deno >/dev/null || { echo 'deno is required to build: brew install deno' >&2; exit 1; }

stage=dist/.stage
rm -rf "$stage"
mkdir -p "$stage"
cp -R src package.json package-lock.json "$stage/"
# 개발 의존성(typescript·esbuild 등)을 빼고 설치해 실행 파일 크기를 줄인다
(cd "$stage" && npm ci --omit=dev --ignore-scripts --no-audit --no-fund --loglevel=error)

out="dist/lurkx${TARGET:+-$TARGET}"
deno compile --quiet -A --no-check --node-modules-dir=manual \
  ${TARGET:+--target "$TARGET"} \
  --output "$out" "$stage/src/cli/main.ts"
rm -rf "$stage"
ls -lh "$out" | awk '{print $5, $NF}'
