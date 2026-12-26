#!/usr/bin/env bash
set -euo pipefail
ext=""
case "$RUNNER_OS" in
  Windows) ext=".exe" ;;
esac
stage="dist/bfpp-${GITHUB_SHA:0:7}-$RUNNER_OS"
mkdir -p "$stage/bin" "$stage/lib" "$stage/include" "$stage/docs" "$stage/examples"
for b in bfpp bfppc bfppdbg; do
  cp "${1:-target/release}/${b}${ext}" "$stage/bin/"
done
cp include/bfpp.h "$stage/include/"
cp README.md "$stage/"
cp docs/*.md "$stage/docs/"
cp -R examples/. "$stage/examples/"
find "${1:-target/release}" -maxdepth 1 -type f \
  \( -name 'libbfpp.so' -o -name 'libbfpp.dylib' \
     -o -name 'bfpp.dll' -o -name 'bfpp.dll.lib' \) \
  -exec cp {} "$stage/lib/" \;
tar -czf "dist/${stage#dist/}.tar.gz" -C dist "${stage#dist/}"
rm -rf "$stage"
