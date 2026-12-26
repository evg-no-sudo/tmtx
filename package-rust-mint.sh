#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
rev=${1:?Specify a positive build number}
[[ $rev =~ ^[1-9][0-9]*$ && $(dpkg --print-architecture) == amd64 ]]
out="${RUST_PKG_DIR:-$PWD/release/rust}"
name=tmtx-rust-preview
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
root="$work/root"
install -Dm755 "$out/$name" "$root/usr/bin/$name"
install -Dm644 rust-ui/README.md "$root/usr/share/doc/$name/README.md"
install -Dm644 rust-ui/LICENSE "$root/usr/share/doc/$name/copyright"
cat rust-ui/vendor/egui-winit/LICENSE-APACHE >>"$root/usr/share/doc/$name/copyright"
desktop-file-validate "packaging/mint/$name.desktop"
install -Dm644 "packaging/mint/$name.desktop" "$root/usr/share/applications/$name.desktop"
bash packaging/rust/icons.sh "$root/usr/share/icons/hicolor"
install -Dm644 rust-ui/icon.png "$root/usr/share/pixmaps/$name.png"
install -Dm755 "$out/tmtx-install" "$root/usr/lib/$name/install"
install -Dm644 packaging/rust/dev.tmtx.rustpreview.update.policy "$root/usr/share/polkit-1/actions/dev.tmtx.rustpreview.update.policy"
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$root/usr/lib/$name/release.gpg"
mkdir "$root/DEBIAN"
chmod -R go-w "$root"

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
Priority: optional
Maintainer: TMTX local builds <build@tmtx.invalid>
Homepage: https://github.com/evg-no-sudo/tmtx
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $deps
Suggests: wl-clipboard, xdg-utils
Description: Experimental Matrix client for test accounts
 For Linux Mint $mint and Ubuntu $base ($suite).
CONTROL
    dpkg-deb --root-owner-group -Zzstd -z3 --build "$root" "$work/${name}_0.1.0-${rev}-ubuntu${base}_amd64.deb"
    test "$(dpkg-deb -f "$work/${name}_0.1.0-${rev}-ubuntu${base}_amd64.deb" Version)" = "$version"
done
(cd "$work"; sha256sum *.deb >"SHA256SUMS-mint-$rev")
mv "$work"/*.deb "$work"/SHA256SUMS-* "$out/"
