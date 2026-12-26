#!/usr/bin/env bash
set -euo pipefail

for arch in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --locked --release --target "$arch"
done

out=target/universal-apple-darwin/release
mkdir -p "$out"
for file in bfpp bfppc bfppdbg libbfpp.dylib; do
  lipo -create "target/aarch64-apple-darwin/release/$file" \
    "target/x86_64-apple-darwin/release/$file" -output "$out/$file"
  strip -x "$out/$file"
  lipo "$out/$file" -verify_arch arm64 x86_64
done
