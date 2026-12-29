#!/bin/bash
# Bundle the four native build outputs in a temporary staging directory.
set -euo pipefail
out=$(cd "$1" && pwd)
stage=$(mktemp -d)
trap 'rm -r "$stage"' EXIT
cp packaging/windows.nsi "$stage/"
cp "$out/QuickCrop-windows-x86_64.exe" "$stage/QuickCrop-x64.exe"
cp "$out/QuickCrop-windows-aarch64.exe" "$stage/QuickCrop-ARM64.exe"
(cd "$stage" && makensis -V2 windows.nsi)
mv "$stage/QuickCrop-windows.exe" "$out/"
./scripts/package-linux.sh "$out"
for arch in x86_64 aarch64; do
  mv "$out/QuickCrop-linux-$arch" "$out/QuickCrop-windows-$arch.exe" "$stage/"
done
