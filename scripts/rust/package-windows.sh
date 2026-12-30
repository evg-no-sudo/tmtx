#!/usr/bin/env bash
# Build the portable ZIP and the per-user installer from a pinned file list.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
out="$root/release/windows"
pkg="$root/packaging/windows"
v=${1:?version}
[[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+-[1-9][0-9]*$ ]]
runtime=$(realpath "${2:?runtime directory}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/stage"
cd "$work/stage"
while read -r hash file; do
    cp "$runtime/$file" .
done < "$pkg/runtime.sha256"
sha256sum --check "$pkg/runtime.sha256"
TMTX_VULKAN_DLL="$PWD/vulkan-1.dll" bash "$root/scripts/rust/build-speech-gpu.sh" windows "$PWD"
cp "$root/LICENSE" "$pkg/THIRD-PARTY.txt" "$out/tmtx.exe" .
cat "$root"/rust-ui/vendor/tinyasr/{ORIGIN.md,LICENSE,SILERO-LICENSE} >>THIRD-PARTY.txt
gpg --batch --dearmor < "$root/packaging/arch/tmtx.asc" > release.gpg
python3 "$pkg/icon.py" "$work/icon.ico"
name=tmtx-$v-windows-x64
makensis -V2 -DSTAGE="$PWD" -DICON="$work/icon.ico" -DVERSION="$v" -DOUTPUT="$work/$name.exe" "$pkg/installer.nsi"
zip -q -1 "$work/$name.zip" ./*
mv "$work/$name.exe" "$work/$name.zip" "$out/"
cd "$out"
sha256sum "$name.exe" "$name.zip" > SHA256SUMS
