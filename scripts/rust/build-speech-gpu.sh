#!/usr/bin/env bash
# The CPU engine stays in the client. Never link the GUI against Vulkan for speech.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
platform=${1:?linux or windows}
case "$platform" in
 linux)   target=x86_64-unknown-linux-gnu; compiler=g++; suffix= ;;
 windows) target=x86_64-pc-windows-gnu; compiler=x86_64-w64-mingw32-g++; suffix=.exe ;;
 *) exit 2 ;;
esac
out=$(realpath -m "${2:?output directory}")/tmtx-speech-gpu$suffix
mode=${TMTX_VULKAN:-auto}
case "$mode" in
 off) exit 0 ;;
 auto|on) ;;
 *) echo 'Expected TMTX_VULKAN=auto, on or off' >&2; exit 2 ;;
esac
mkdir -p "$(dirname "$out")"
if [[ -n ${TMTX_SPEECH_WORKER:-} ]]; then
    install -m755 "$TMTX_SPEECH_WORKER" "$out"
    exit 0
fi
# A host executable must never be copied into an older Debian sysroot build.
if [[ -n ${DEBIAN_SYSROOT:-} ]] || ! command -v glslc >/dev/null; then
    echo 'Vulkan worker unavailable. For cross-version Debian supply TMTX_SPEECH_WORKER. Native builds need glslc.' >&2
    [[ $mode == auto ]] && exit 0
    exit 1
fi
include="${VULKAN_SDK:-/usr}/include"
if [[ ! -f $include/vulkan/vulkan.hpp ]]; then
    echo 'Vulkan development headers missing.' >&2
    [[ $mode == auto ]] && exit 0
    exit 1
fi
src=$(cargo metadata --format-version 1 --manifest-path "$root/rust-ui/Cargo.toml" --locked --filter-platform "$target" |
    python3 -c 'import json,pathlib,sys
[p] = [p for p in json.load(sys.stdin)["packages"] if p["name"] == "whisper-rs-sys"]
print(pathlib.Path(p["manifest_path"]).parent / "whisper.cpp")')
build="${TMTX_SPEECH_BUILD:-$root/build-speech}/$platform"
mkdir -p "$build"
args=(-DVulkan_INCLUDE_DIR="$include" -DVulkan_GLSLC_EXECUTABLE="$(command -v glslc)")
libs=(-ldl -lvulkan)
if [[ $platform == windows ]]; then
    # Generate the import library from the same verified loader as the installer.
    dll=${TMTX_VULKAN_DLL:?path to bundled vulkan-1.dll}
    { echo 'LIBRARY vulkan-1.dll'; echo EXPORTS
      x86_64-w64-mingw32-objdump -p "$dll" | awk '/\] vk[A-Z]/{print $NF}'
    } >"$build/vulkan.def"
    grep -qx vkGetInstanceProcAddr "$build/vulkan.def"
    x86_64-w64-mingw32-dlltool -d "$build/vulkan.def" -l "$build/libvulkan-1.a"
    args+=(-DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64
        -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc -DCMAKE_CXX_COMPILER="$compiler"
        -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres -DCMAKE_C_FLAGS="${CMAKE_C_FLAGS:-}"
        -DVulkan_LIBRARY="$build/libvulkan-1.a")
    libs=("$build/libvulkan-1.a" -ladvapi32)
elif [[ -n ${VULKAN_SDK:-} ]]; then
    libs=(-ldl -L"$VULKAN_SDK/lib" -L"$VULKAN_SDK/lib/x86_64-linux-gnu" -lvulkan)
fi
cmake -S "$src" -B "$build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_AVX=OFF -DGGML_AVX2=OFF \
    -DGGML_FMA=OFF -DGGML_F16C=OFF -DGGML_SSE42=OFF -DGGML_BMI2=OFF -DGGML_VULKAN=ON \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_SERVER=OFF "${args[@]}"
cmake --build "$build" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-3}" --target whisper
cd "$build"
"$compiler" -std=c++17 -O2 -s -I"$src/include" -I"$src/ggml/include" \
    "$root/rust-ui/speech-gpu/worker.cpp" -o "$out" -Wl,--start-group \
    src/*whisper.a ggml/src/*ggml*.a ggml/src/ggml-vulkan/*ggml-vulkan.a \
    -Wl,--end-group "${libs[@]}" -pthread
