#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
test -f src/rust/Cargo.lock
mkdir -p tools
if [[ -f /etc/linuxmint/info ]]; then
  exec bash scripts/qt/prepare-mint.sh
fi
pacman -Sp --print-format '%l %h' cmake ninja nasm clang20 llvm20-libs squashfs-tools > deps/current-packages
while read -r url hash; do
  file="deps/${url##*/}"
  [[ "$url" == https://* && "$hash" =~ ^[a-f0-9]{64}$ ]]
  curl -fsSL --retry 2 "$url" -o "$file"
  echo "$hash  $file" | sha256sum -c -
  bsdtar xf "$file" -C tools usr
done <deps/current-packages
bash scripts/qt/prepare-common.sh
