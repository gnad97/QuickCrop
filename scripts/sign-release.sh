#!/bin/bash
set -euo pipefail
tag=$1
dir=$2
notes=$PWD/release-notes.md
printf 'Windows · Run QuickCrop-windows.exe.\n\nLinux X11 / Wayland · Extract and open **Install QuickCrop**.\n\nChoose **Auto Update** in the tray menu or **Check for updates** in **About**.\n\n' > "$notes"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
printf '%s\n' "$QUICKCROP_SIGNING_KEY" > "$tmp/key"
unset QUICKCROP_SIGNING_KEY
openssl pkey -in "$tmp/key" -pubout -outform DER | tail -c 32 | cmp - packaging/update-key.bin
openssl pkey -in "$tmp/key" -pubout -out "$tmp/pub"
cd "$dir"
assets=(QuickCrop-macos-universal.zip QuickCrop-windows.exe QuickCrop-linux.tar.gz)
test "$(find . -mindepth 1 | wc -l)" -eq "${#assets[@]}"
for asset in "${assets[@]}"; do
  test -s "$asset" && test ! -L "$asset" || exit 1
  { printf '%s\n%s\n' "$tag" "$asset"; cat "$asset"; } > "$tmp/message"
  openssl pkeyutl -sign -rawin -inkey "$tmp/key" -in "$tmp/message" -out "$tmp/signature"
  openssl pkeyutl -verify -rawin -pubin -inkey "$tmp/pub" -in "$tmp/message" -sigfile "$tmp/signature"
  hex=$(od -An -v -tx1 "$tmp/signature" | tr -d '[:space:]')
  printf '<!-- quickcrop-ed25519 %s %s -->\n' "$asset" "$hex" >> "$notes"
done
