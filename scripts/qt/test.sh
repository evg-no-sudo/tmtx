#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/qt/env.sh
export CARGO_NET_OFFLINE=true HOME=$ROOT/deps/test-home QT_QPA_PLATFORM=offscreen
unset DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
mkdir -p "$HOME"
case "$1" in
 rust)
   export CARGO_PROFILE_TEST_DEBUG=0
   args=(--offline --locked --manifest-path src/rust/Cargo.toml -j4)
   bin=$(cargo test "${args[@]}" --lib --no-run --message-format=json | python3 -c '
import json,sys
for line in sys.stdin:
    obj=json.loads(line)
    if obj["reason"]=="compiler-message":
        print(obj["message"]["rendered"],file=sys.stderr)
    if obj.get("executable") and obj["profile"]["test"]:
        print(obj["executable"])')
   [[ "$bin" == "$ROOT"/src/rust/target/debug/deps/telematrix_protocol-* && -x "$bin" ]]
   bash audit/mock-tests.sh "${bin#"$ROOT"/}"
   cargo test "${args[@]}" --doc ;;

 cpp) cmake -S src -B build-tests -G Ninja -DCMAKE_BUILD_TYPE=Debug -DTELEMATRIX_BUILD_TESTS=ON
 cmake --build build-tests -j3 --target telematrix_cpp_tests
 ctest --test-dir build-tests --output-on-failure ;;
 *) echo "Usage: bash scripts/qt/test.sh cpp|rust" >&2; exit 2 ;;
esac
