#!/bin/bash
set -euo pipefail
out=$(cd "$1" && pwd)
stage=$(mktemp -d)
trap 'rm -r "$stage"' EXIT
for arch in x86_64 aarch64; do
  mkdir "$stage/$arch"
  install -m755 "$out/QuickCrop-linux-$arch" "$stage/$arch/quickcrop"
done
install -m755 packaging/install-linux.sh "$stage/Install QuickCrop"
cp packaging/logo.png "$stage/QuickCrop.png"
tar -C "$stage" -czf "$out/QuickCrop-linux.tar.gz" 'Install QuickCrop' QuickCrop.png x86_64/quickcrop aarch64/quickcrop
