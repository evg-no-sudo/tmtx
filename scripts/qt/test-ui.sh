#!/usr/bin/env bash
# Link a disposable GUI smoke test with the existing Release objects.
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/qt/env.sh
export HOME=$ROOT/deps/test-home QT_QPA_PLATFORM=offscreen
unset DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR
cd build
python3 - <<'PY'
import subprocess,shlex
commands=subprocess.check_output(['ninja','-t','commands','TeleMatrix'],text=True).splitlines()
compile=next(shlex.split(c) for c in commands if " -c " in c and shlex.split(c)[-1].endswith("/src/src/main.cpp"))
subprocess.run(compile[:compile.index('-MD')]+['-c','../packaging/ui-smoke.cpp','-o','smoke.o'],check=True)
link=shlex.split(commands[-1])[2:-2]
link[link.index('CMakeFiles/TeleMatrix.dir/src/main.cpp.o')]='smoke.o'
link[link.index('-o')+1]='ui-smoke'
subprocess.run(link,check=True)
PY
ulimit -c 0
if [[ ${1:-} == --isolated ]]; then
    # Qt Multimedia probes audio sockets even in offscreen mode.
    exec timeout -k 2 45 bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL \
        --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
        --proc /proc --dev /dev --tmpfs /tmp --tmpfs /home --dir /home/test --tmpfs /run \
        --ro-bind /etc/fonts /etc/fonts --ro-bind "$ROOT/tools" "$ROOT/tools" \
        --ro-bind "$ROOT/build/ui-smoke" /test --clearenv --setenv QT_QPA_PLATFORM offscreen \
        --setenv HOME /home/test --setenv LD_LIBRARY_PATH "$LD_LIBRARY_PATH" \
        --setenv QT_PLUGIN_PATH "$ROOT/tools/qt/plugins" --chdir /tmp /test
fi
timeout -k 2 45 ./ui-smoke
