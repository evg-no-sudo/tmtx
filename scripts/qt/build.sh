#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/qt/env.sh
export HOME=$ROOT/deps/home CARGO_NET_OFFLINE=true
unset DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR
if ! test -f tools/lib/pkgconfig/libavcodec.pc; then
 gpgv --keyring "$ROOT/deps/ffmpeg.gpg" deps/ffmpeg-7.1.6.tar.xz.asc deps/ffmpeg-7.1.6.tar.xz
 tar xf deps/ffmpeg-7.1.6.tar.xz -C deps
 (cd deps/ffmpeg-7.1.6 && ./configure --prefix="$ROOT/tools" --disable-autodetect --enable-shared --disable-static --disable-programs --disable-doc --disable-avdevice --disable-avfilter --disable-encoders --disable-muxers --disable-debug && make -j14 && make install)
fi
case "${1:-Release}" in
  Debug) dir=build-tests; mode=Debug ;;
  Release) dir=build; mode=Release ;;
  *) echo "Usage: bash scripts/qt/build.sh [Debug|Release]" >&2; exit 2 ;;
esac
rpath="$ROOT/tools/lib"
if [[ -n ${QT_ROOT:-} ]]; then rpath+=";$QT_ROOT/lib;$QT_ROOT"; fi
cmake -S src -B "$dir" -G Ninja -DCMAKE_BUILD_TYPE="$mode" "-DTELEMATRIX_LOCAL_RPATH=$rpath" \
  -DTELEMATRIX_BUILD_TESTS="$([[ $mode = Debug ]] && echo ON || echo OFF)"
cmake --build "$dir" -j"${BUILD_JOBS:-6}" --target TeleMatrix
