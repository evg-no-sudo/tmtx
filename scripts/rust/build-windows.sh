#!/usr/bin/env bash
# Cross-build from Linux with the MinGW-w64 POSIX toolchain.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
target=x86_64-pc-windows-gnu
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/rust-ui/target}"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
python3 "$root/packaging/windows/icon.py" tmtx.ico
echo '1 ICON "tmtx.ico"' > tmtx.rc
x86_64-w64-mingw32-windres -i tmtx.rc -o icon.o
args=(--locked --manifest-path "$root/rust-ui/Cargo.toml" --target "$target")
cargo test "${args[@]}" --bin tmtx --no-run
cargo rustc "${args[@]}" --bin tmtx -- -C "link-arg=$work/icon.o"
mkdir -p "$root/release/windows"
x86_64-w64-mingw32-strip --strip-unneeded -o "$root/release/windows/tmtx.exe" "$CARGO_TARGET_DIR/$target/debug/tmtx.exe"
