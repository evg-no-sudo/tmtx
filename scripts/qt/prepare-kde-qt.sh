#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
base=https://mirror.yandex.ru/mirrors/qt.io/online/qtsdkrepository/linux_x64/desktop/qt6_6121/qt6_6121
mkdir -p deps/qt-kde
while read -r path; do
  file=deps/qt-kde/${path##*/}
  curl -fsSL --retry 2 --max-time 300 "$base/$path" -o "$file"
done <scripts/qt/qt-kde.urls
sha256sum -c scripts/qt/qt-kde.sha256
while read -r hash file; do 7z x -y -otools/qt-kde "$file" >/dev/null; done <scripts/qt/qt-kde.sha256
