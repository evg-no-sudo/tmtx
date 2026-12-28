#!/usr/bin/env bash
# Linux Mint 22.x / Ubuntu 24.04 amd64, local toolchain only.
set -euo pipefail
cd "$(dirname "$0")/../.."
test "$(dpkg --print-architecture)" = amd64
mkdir -p deps/mint deps/qt tools
(
  cd deps/mint
  apt-get download patchelf cmake cmake-data ninja-build nasm libclang1-18 libclang-common-18-dev \
    libjsoncpp25 librhash0 libarchive13t64 libdbus-1-dev libssl-dev libgl-dev \
    libglx-dev libopengl-dev libegl-dev libvulkan-dev libllvm18 clang-18 libclang-cpp18 libuv1t64
  for f in *.deb; do dpkg-deb -x "$f" ../../tools; done
)
source scripts/qt/env.sh
for name in crypto ssl dbus-1 GL EGL GLX OpenGL; do
  link="$MINT_LIB/lib$name.so"
  target=$(basename "$(readlink "$link")")
  test -f "/usr/lib/x86_64-linux-gnu/$target"
  ln -sfn "/usr/lib/x86_64-linux-gnu/$target" "$link"
done
sed -i "s|=/usr|=$ROOT/tools/usr|g" "$MINT_LIB/pkgconfig/dbus-1.pc"
base=https://mirror.yandex.ru/mirrors/qt.io/online/qtsdkrepository/linux_x64/desktop/qt6_6101/qt6_6101
while read -r path; do
  file=deps/qt/${path##*/}
  curl -fsSL --retry 2 --max-time 300 "$base/$path" -o "$file"
done <scripts/qt/qt-mint.urls
sha256sum -c scripts/qt/qt-mint.sha256
while read -r hash file; do 7z x -y "-o$QT_ROOT" "$file" >/dev/null; done <scripts/qt/qt-mint.sha256
printf '[Paths]\nPrefix=..\n' >"$QT_ROOT/bin/qt.conf"
bash scripts/qt/prepare-common.sh
