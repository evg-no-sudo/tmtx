#!/usr/bin/env bash
# Build the same set of launcher assets for both package formats.
set -euo pipefail
out=${1:?destination directory}
name=tmtx-rust-preview
svg=src/resources/icons/tmtx.svg
install -Dm644 "$svg" "$out/scalable/apps/$name.svg"
for size in 16 22 24 32 48 64 96 128 256; do
    dir="$out/${size}x${size}/apps"
    mkdir -p "$dir"
    gdk-pixbuf-thumbnailer -s "$size" "$svg" "$dir/$name.png"
    chmod 644 "$dir/$name.png"
done
