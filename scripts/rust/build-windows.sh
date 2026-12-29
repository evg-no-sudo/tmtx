#!/usr/bin/env bash
# Cross-build from Linux with the MinGW-w64 POSIX toolchain.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
target=x86_64-pc-windows-gnu
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/rust-ui/target}"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
export CMAKE_SYSTEM_NAME=Windows CMAKE_RC_COMPILER=x86_64-w64-mingw32-windres
export GGML_NATIVE=OFF GGML_OPENMP=OFF GGML_AVX=OFF GGML_AVX2=OFF GGML_FMA=OFF GGML_F16C=OFF GGML_SSE42=OFF GGML_BMI2=OFF
export CXXFLAGS_x86_64_pc_windows_gnu=-O2
export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu="${BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu:---target=x86_64-w64-mingw32 -isystem /usr/x86_64-w64-mingw32/include}"
# Do not inherit the Linux-only Cargo config. Windows uses a 32-bit C long.
unset WHISPER_DONT_GENERATE_BINDINGS
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
python3 "$root/packaging/windows/icon.py" tmtx.ico
echo '1 ICON "tmtx.ico"' > tmtx.rc
"$CMAKE_RC_COMPILER" -i tmtx.rc -o icon.o
args=(--locked --manifest-path "$root/rust-ui/Cargo.toml" --target "$target")
# Some MinGW versions of CMake omit lib from the static archive names.
if ! cargo build "${args[@]}" -p whisper-rs; then
    changed=0
    for lib in "$CARGO_TARGET_DIR/$target/debug/build/"whisper-rs-sys-*/out/build/ggml/src/ggml*.a; do
        if [[ -f $lib && ! -e ${lib%/*}/lib${lib##*/} ]]; then
            ln -s "${lib##*/}" "${lib%/*}/lib${lib##*/}"
            changed=1
        fi
    done
    ((changed)) || exit 1
    cargo build "${args[@]}" -p whisper-rs
fi
cargo test "${args[@]}" --bin tmtx --no-run
cargo rustc "${args[@]}" --bin tmtx -- -C "link-arg=$work/icon.o"
mkdir -p "$root/release/windows"
x86_64-w64-mingw32-strip --strip-unneeded -o "$root/release/windows/tmtx.exe" "$CARGO_TARGET_DIR/$target/debug/tmtx.exe"
