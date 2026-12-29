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
for arch in x86_64 aarch64; do
  mkdir "$stage/$arch"
  install -m755 "$out/QuickCrop-linux-$arch" "$stage/$arch/quickcrop"
done
install -m755 packaging/install-linux.sh "$stage/Install QuickCrop"
cp packaging/logo.png "$stage/QuickCrop.png"
tar -C "$stage" -czf "$out/QuickCrop-linux.tar.gz" 'Install QuickCrop' QuickCrop.png x86_64/quickcrop aarch64/quickcrop
for arch in x86_64 aarch64; do
  mv "$out/QuickCrop-linux-$arch" "$out/QuickCrop-windows-$arch.exe" "$stage/"
done
