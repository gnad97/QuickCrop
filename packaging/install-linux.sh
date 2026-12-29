#!/bin/sh
# Per-user installation. No root privileges or desktop-specific configuration.
set -eu
cd "$(dirname "$0")"
report() {
  printf '%s\n' "$1" >&2
  if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    zenity --error --title=QuickCrop --no-markup --text="$1" 2>/dev/null ||
      kdialog --error "$1" 2>/dev/null || notify-send QuickCrop "$1" || true
  fi
}
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  aarch64|arm64) arch=aarch64 ;;
  *) report "QuickCrop requires x64 or ARM64."; exit 1 ;;
esac
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
dest="$data/quickcrop"
mkdir -p "$dest" "$data/applications"
tmp=$(mktemp -d "$dest/.install.XXXXXXXX")
trap 'rm -r "$tmp"' EXIT
install -m755 "$arch/quickcrop" "$tmp/quickcrop"
# Check the loader and libraries before replacing a working installation.
if ! output=$("$tmp/quickcrop" --version 2>&1); then
  report "QuickCrop cannot run on this system. $output"
  exit 1
fi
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
# A file manager has no terminal. Surface startup errors on the desktop.
log="${XDG_STATE_HOME:-"$HOME/.local/state"}/quickcrop"
mkdir -p "$log"
(
  "$dest/quickcrop" --settings >"$log/startup.log" 2>&1 &
  pid=$!
  sleep 1
  if ! kill -0 "$pid" 2>/dev/null; then
    wait "$pid" || report "QuickCrop could not start. See $log/startup.log"
  fi
) </dev/null >/dev/null 2>&1 &
