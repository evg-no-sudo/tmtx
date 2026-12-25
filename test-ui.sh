#!/usr/bin/env bash
# Link a disposable GUI smoke test with the existing Release objects.
set -euo pipefail
cd "$(dirname "$0")"
source env.sh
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
./ui-smoke
