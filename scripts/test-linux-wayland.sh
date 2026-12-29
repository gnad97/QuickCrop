#!/bin/sh
# Native Wayland client, Weston nested in Xvfb. The portal only serves a test PNG.
set -eu
export QC_BIN=$(realpath "${1:-target/compact/quickcrop}")
export QC_PORTAL=$(realpath "$(dirname "$0")/tests/wayland-portal.py")
export QC_SAMPLE=$(realpath "${2:-assets/ocr-warmup/vi.png}")
sandbox=$(mktemp -d)
trap 'rm -r "$sandbox"' EXIT
mkdir "$sandbox/Desktop"
export HOME="$sandbox" XDG_CONFIG_HOME="$sandbox/config" XDG_RUNTIME_DIR="$sandbox"
xvfb-run -a -s "-screen 0 1280x960x24" dbus-run-session -- sh -eu <<'SESSION'
unset WAYLAND_DISPLAY WAYLAND_SOCKET
weston --backend=x11-backend.so --socket=wayland-qc --width=1100 --height=840 --idle-time=0 >"$HOME/weston.log" 2>&1 &
server=$!
/usr/bin/python3 "$QC_PORTAL" "$QC_SAMPLE" >"$HOME/portal.log" 2>&1 &
portal=$!
trap 'cat "$HOME"/*.log; kill $server $portal ${app:-} 2>/dev/null || true' EXIT
sleep 2
xdotool mousemove 120 120
id=$(xdotool getmouselocation --shell | sed -n "s/^WINDOW=//p")
test -n "$id"
xdotool windowfocus "$id"
# No XWayland fallback is possible for the application.
env -u DISPLAY WAYLAND_DISPLAY=wayland-qc XDG_SESSION_TYPE=wayland "$QC_BIN" >"$HOME/app.log" 2>&1 &
app=$!
for i in $(seq 1 100); do
    kill -0 "$app"
    grep -q 'hotkey to overlay' "$HOME/app.log" && break
    sleep .1
done
grep -q 'hotkey to overlay' "$HOME/app.log"
test "$(grep -c 'Screenshot requested' "$HOME/portal.log")" = 1
sleep .25
xdotool mousemove --window "$id" 400 355 mousedown 1 mousemove --window "$id" 650 409 sleep .3 mouseup 1 sleep .5 key ctrl+s
for i in $(seq 1 50); do
    kill -0 "$app"
    if find "$HOME" -name 'QuickCrop *.png' -size +0c | grep -q .; then
        echo 'Wayland selection saved'
        exit 0
    fi
    sleep .1
done
exit 1
SESSION
