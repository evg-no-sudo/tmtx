#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
rev=${1:?Specify a positive build number}
[[ $rev =~ ^[1-9][0-9]*$ && $(dpkg --print-architecture) == amd64 ]]
out="${RUST_PKG_DIR:-$PWD/release/rust}"
name=tmtx
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
root="$work/root"
bash packaging/rust/deb-stage.sh "$out" "$root"

# Cinnamon's application list can replace a themed icon with a gear when
# its lookup cache is stale. Use a GFileIcon there and keep hicolor for the panel.
launcher="$root/usr/share/applications/$name.desktop"
test -s "$root/usr/share/pixmaps/$name.png"
sed -i "s|^Icon=.*|Icon=/usr/share/pixmaps/$name.png|" "$launcher"
desktop-file-validate "$launcher"

for suite in noble resolute; do
    if [[ $suite == noble ]]; then base=24.04 mint=22 glibc=2.39; else base=26.04 mint=27 glibc=2.43; fi
    echo "$base 0.1.0-$rev" >"$root/usr/lib/$name/target"
    (cd "$root"; find usr -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum >DEBIAN/md5sums)
    version="0.1.0-${rev}+ubuntu$base"
    deps=$(sed "s/libc6 /libc6(>=$glibc) /;s/ /, /g;s/libc6(>=/libc6 (>= /" packaging/mint/rust.depends)
    cat >"$root/DEBIAN/control" <<CONTROL
Package: $name
Version: $version
Architecture: amd64
Section: net
Conflicts: tmtx-rust-preview
Replaces: tmtx-rust-preview
Priority: optional
Maintainer: TMTX local builds <build@tmtx.invalid>
Homepage: https://github.com/evg-no-sudo/tmtx
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $deps
Suggests: wl-clipboard, xdg-utils
Description: Matrix desktop client for encrypted chats and file sharing (beta)
 For Linux Mint $mint and Ubuntu $base ($suite).
CONTROL
    dpkg-deb --root-owner-group -Zzstd -z3 --build "$root" "$work/${name}_0.1.0-${rev}-ubuntu${base}_amd64.deb"
    test "$(dpkg-deb -f "$work/${name}_0.1.0-${rev}-ubuntu${base}_amd64.deb" Version)" = "$version"
done
(cd "$work"; sha256sum *.deb >"SHA256SUMS-mint-$rev")
mv "$work"/*.deb "$work"/SHA256SUMS-* "$out/"
