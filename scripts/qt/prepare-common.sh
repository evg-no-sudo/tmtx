#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
bash deps/rust.sh
grep -E '  deps/(rustc|cargo|rust-std)-.*gnu.tar.xz$' artifacts/SHA256SUMS | sha256sum -c -
source scripts/qt/env.sh
for part in cargo rust-std rustc; do
  f="deps/$part-1.96.0-x86_64-unknown-linux-gnu"
  tar xf "$f.tar.xz" -C deps
  "$f/install.sh" --prefix="$ROOT/tools" --disable-ldconfig
done
curl -fsSL --retry 2 https://ffmpeg.org/releases/ffmpeg-7.1.6.tar.xz -o deps/ffmpeg-7.1.6.tar.xz
grep '  deps/ffmpeg-7.1.6.tar.xz$' artifacts/SHA256SUMS | sha256sum -c -
gpgv --keyring "$ROOT/deps/ffmpeg.gpg" deps/ffmpeg-7.1.6.tar.xz.asc deps/ffmpeg-7.1.6.tar.xz
bash deps/fetch.sh
