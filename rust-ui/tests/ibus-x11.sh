#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Usage: bash rust-ui/tests/ibus-x11.sh /path/to/tmtx-rust-preview
set -euo pipefail
app=$(realpath "${1:?pass the TMTX executable}")
home=$(mktemp -d)
trap 'rm -rf -- "$home"' EXIT
# Keep the layout, clipboard, IBus engine and test profile off the desktop.
env -i USER="$USER" PATH="$PATH" HOME="$home" XDG_RUNTIME_DIR="$home" LANG=ru_RU.UTF-8 \
    XMODIFIERS=@im=ibus LIBGL_ALWAYS_SOFTWARE=1 \
    xvfb-run -a -s '-screen 0 1160x860x24 -noreset' dbus-run-session -- bash -eu -s -- "$app" <<'GUEST'
ibus-daemon --xim --panel=disable --config=disable --emoji-extension=disable &
daemon=$!
trap 'kill "$daemon" 2>/dev/null || true' EXIT
timeout 8 bash -c 'until ibus engine xkb:us::eng 2>/dev/null; do sleep .2; done'
setxkbmap -layout us,ru
"$1" --demo &
client=$!
trap 'kill "$client" "$daemon" 2>/dev/null || true' EXIT
timeout 10 xdotool search --sync --onlyvisible --name '^TMTX$' windowfocus
sleep 1
xdotool mousemove 180 126 click 1 sleep .4 mousemove 480 668 click 1 sleep .3
# Send physical keycodes. Pasting or injecting a Unicode string skips XIM.
python3 - <<'PYTHON'
import ctypes as c
import time
x = c.CDLL("libX11.so.6")
xt = c.CDLL("libXtst.so.6")
x.XOpenDisplay.restype = c.c_void_p
display = c.c_void_p(x.XOpenDisplay(None))
assert display
for group, keys in [(1, [42, 43, 56, 40, 28, 57, 65, 10, 11, 12]), (0, [65, 38, 56, 54])]:
    assert x.XkbLockGroup(display, 0x100, group)
    x.XSync(display, 0)
    time.sleep(.2)
    for code in keys:
        for pressed in (1, 0):
            xt.XTestFakeKeyEvent(display, code, pressed, 0)
        x.XSync(display, 0)
        time.sleep(.1)
PYTHON
xdotool key ctrl+a sleep .2 key ctrl+c sleep .2
actual=$(timeout 3 xclip -o -selection clipboard)
[[ $actual == 'привет 123 abc' ]] || { echo "Unexpected draft: $actual" >&2; exit 1; }
echo "IBus X11 OK"
GUEST
