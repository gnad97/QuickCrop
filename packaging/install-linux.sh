#!/bin/sh
# Per-user installation. No root privileges or desktop-specific configuration.
set -eu
cd "$(dirname "$0")"
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  aarch64|arm64) arch=aarch64 ;;
  *) echo "QuickCrop requires x64 or ARM64." >&2; exit 1 ;;
esac
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
dest="$data/quickcrop"
mkdir -p "$dest" "$data/applications"
tmp=$(mktemp -d "$dest/.install.XXXXXXXX")
trap 'rm -r "$tmp"' EXIT
install -m755 "$arch/quickcrop" "$tmp/quickcrop"
install -m644 QuickCrop.png "$tmp/QuickCrop.png"
# Desktop entry strings and Exec each have an escaping pass.
exe=$(printf '%s' "$dest/quickcrop" | sed 's/["$`\\]/\\&/g;s/%/%%/g;s/\\/\\\\/g')
icon=$(printf '%s' "$dest/QuickCrop.png" | sed 's/\\/\\\\/g')
cat > "$tmp/quickcrop.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=QuickCrop
Exec="$exe"
Icon=$icon
Terminal=false
Categories=Graphics;Utility;
DESKTOP
mv -f "$tmp/QuickCrop.png" "$dest/"
mv -f "$tmp/quickcrop" "$dest/"
mv -f "$tmp/quickcrop.desktop" "$data/applications/"
"$dest/quickcrop" --settings </dev/null >/dev/null 2>&1 &
