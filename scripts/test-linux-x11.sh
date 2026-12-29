#!/bin/sh
# Exercise the installed binary in a disposable X11 session, including its own
# clipboard, preferences and home directory. Requires Xvfb, xauth, dbus-run-session,
# xdotool, xclip and a Vulkan driver (Mesa lavapipe is enough).
set -eu
binary=$(realpath "${1:-target/compact/quickcrop}")
test -x "$binary"
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
mkdir -p "$sandbox/Desktop"
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11 HOME="$sandbox" XDG_CONFIG_HOME="$sandbox/config" XDG_RUNTIME_DIR="$sandbox"
xvfb-run -a -s "-screen 0 1024x768x24" dbus-run-session -- sh -eu -s "$binary" <<'SESSION'
"$1" >"$HOME/app.log" 2>&1 &
app=$!
trap 'cat "$HOME/app.log"; kill "$app" 2>/dev/null || true' EXIT
visible() {
    xdotool search --onlyvisible --name QuickCrop >/dev/null 2>&1
}
wait_for() {
    tries=0
    until "$@"; do
        kill -0 "$app"
        tries=$((tries+1))
        if [ "$tries" -gt 100 ]; then echo "Timeout waiting for $*" >&2; exit 1; fi
        sleep .1
    done
}
closed() { ! visible; }
select_region() {
    xdotool key ctrl+shift+2
    wait_for visible
    xdotool mousemove 100 100 mousedown 1 mousemove 690 430 sleep .3 mouseup 1
    sleep .6
    xdotool mousemove 220 220
    sleep .2
}
sleep 2
select_region
xdotool key Tab
wait_for closed
test "$(xclip -selection clipboard -o)" = '#000000'
echo "Tab copied the HEX value and closed the overlay"
sleep .4
select_region
xdotool key ctrl+c
wait_for closed
has_png() { xclip -selection clipboard -t image/png -o >"$HOME/crop.png" 2>/dev/null && test -s "$HOME/crop.png"; }
wait_for has_png
echo "Ctrl+C copied a PNG"
sleep .4
select_region
xdotool key ctrl+s
wait_for closed
saved() { find "$HOME" -name 'QuickCrop *.png' -size +0c | grep -q .; }
wait_for saved
echo "Ctrl+S saved a PNG"
SESSION
