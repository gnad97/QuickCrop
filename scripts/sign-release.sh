#!/bin/bash
set -euo pipefail
tag=$1
dir=$2
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
printf '%s\n' "$QUICKCROP_SIGNING_KEY" > "$tmp/key"
unset QUICKCROP_SIGNING_KEY
openssl pkey -in "$tmp/key" -pubout -outform DER | tail -c 32 | cmp - packaging/update-key.bin
openssl pkey -in "$tmp/key" -pubout -out "$tmp/pub"
cd "$dir"
assets=(QuickCrop-macos-universal.zip QuickCrop-windows-x86_64.exe QuickCrop-linux-x86_64 QuickCrop-linux-aarch64)
test "$(find . -mindepth 1 | wc -l)" -eq "${#assets[@]}"
for asset in "${assets[@]}"; do
  test -s "$asset" && test ! -L "$asset" || exit 1
  { printf '%s\n%s\n' "$tag" "$asset"; cat "$asset"; } > "$tmp/message"
  openssl pkeyutl -sign -rawin -inkey "$tmp/key" -in "$tmp/message" -out "$asset.sig"
  openssl pkeyutl -verify -rawin -pubin -inkey "$tmp/pub" -in "$tmp/message" -sigfile "$asset.sig"
done
shasum -a 256 "${assets[@]}" > SHA256SUMS
