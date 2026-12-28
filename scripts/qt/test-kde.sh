#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/qt/env.sh
export HOME=$ROOT/deps/test-home QT_QPA_PLATFORM=offscreen
unset DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
export QT_PLUGIN_PATH="$ROOT/tools/qt-kde/plugins"
export LD_LIBRARY_PATH="$ROOT/tools/qt-kde/lib:$ROOT/tools/qt-kde:$ROOT/tools/lib:$MINT_LIB"
test -e "$QT_PLUGIN_PATH/platforms/libqwayland.so"
/lib64/ld-linux-x86-64.so.2 --list build-tests/tests/tst_visible_animation_timer | grep 'qt-kde/lib/libQt6Core'
ctest --test-dir build-tests --output-on-failure --no-tests=error
