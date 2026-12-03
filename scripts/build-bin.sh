#!/bin/sh
# lurkx 실행 파일 하나를 만든다 (Rust, rust/). 빌드할 때만 Rust(rustup)가 필요하다.
#   sh scripts/build-bin.sh                              → dist/lurkx (이 Mac 의 CPU 용)
#   TARGET=x86_64-apple-darwin sh scripts/build-bin.sh   → dist/lurkx-x86_64-apple-darwin (Intel Mac)
#   TARGET=aarch64-apple-darwin sh scripts/build-bin.sh  → dist/lurkx-aarch64-apple-darwin (Apple Silicon)
# 컴파일러 버전·대상은 rust/rust-toolchain.toml 에 고정돼 있다. 브라우저는 설치된 Google Chrome 을 쓴다.
set -eu
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { echo 'Rust is required to build: https://rustup.rs' >&2; exit 1; }

mkdir -p dist
out="dist/lurkx${TARGET:+-$TARGET}"
# rust/ 안에서 실행해야 rust-toolchain.toml 을 따른다
(cd rust && cargo build --quiet --release --locked ${TARGET:+--target "$TARGET"})
cp "rust/target/${TARGET:+$TARGET/}release/lurkx" "$out"
ls -lh "$out" | awk '{print $5, $NF}'
