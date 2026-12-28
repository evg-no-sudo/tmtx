#!/usr/bin/env bash
# Build on matching amd64 Debian or link against an extracted Debian sysroot.
# For merged /usr add lib -> usr/lib and lib64 -> usr/lib64 in the sysroot.
# The loader symlink must resolve within the sysroot, e.g. for Debian 11/12
# lib64/ld-linux-x86-64.so.2 -> ../lib/x86_64-linux-gnu/ld-linux-x86-64.so.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
rev=${1:?Specify a positive build number}
release=${2:?Specify the Debian major version}
[[ $rev =~ ^[1-9][0-9]*$ && $(dpkg --print-architecture) == amd64 ]]
features=()
case "$release" in
    10) glibc=2.28; features=(--features debian10) ;;
    11) glibc=2.31; features=(--features mpv1) ;;
    12) glibc=2.36 ;;
    13) glibc=2.41 ;;
    *) echo "Unsupported Debian release" >&2; exit 1 ;;
esac
out=${RUST_PKG_DIR:-"$PWD/release/rust"}
mkdir -p "$out"
name=tmtx
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
root="$work/root"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust-ui/target}"
export CARGO_PROFILE_DEV_DEBUG=0
args=()
if [[ -n ${DEBIAN_SYSROOT:-} ]]; then
    sysroot=$(realpath "$DEBIAN_SYSROOT")
    lib="$sysroot/usr/lib/x86_64-linux-gnu"
    [[ -f "$lib/Scrt1.o" && -f "$lib/libc.so" && -f "$sysroot/lib/x86_64-linux-gnu/libc.so.6" ]]
    # Older Debian libc6-dev uses absolute symlinks, which would resolve
    # against the build host if passed directly to the linker.
    mkdir "$work/links"
    for file in "$lib"/lib*.so; do
        if [[ -L $file && $(readlink "$file") == /lib/* ]]; then
            ln -s "$sysroot$(readlink "$file")" "$work/links/$(basename "$file")"
        fi
    done
    args=(-C "link-arg=-L$work/links" -C "link-arg=--sysroot=$sysroot" -C "link-arg=-B$lib/"
          -C "link-arg=-L$lib" -C "link-arg=-L$sysroot/lib/x86_64-linux-gnu" -C link-arg=-fuse-ld=bfd)
else
    . /etc/os-release
    [[ $ID == debian && $VERSION_ID == "$release" ]] || { echo "Use Debian $release or specify DEBIAN_SYSROOT" >&2; exit 1; }
fi

for bin in tmtx tmtx-install; do
    cargo rustc --manifest-path rust-ui/Cargo.toml --locked "${features[@]}" --bin "$bin" -- "${args[@]}"
    dest="$work/$bin"
    strip --strip-unneeded -o "$dest" "$CARGO_TARGET_DIR/debug/$bin"
    python3 packaging/rust/remap.py "$dest"
    required=$(readelf --version-info "$dest" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
    dpkg --compare-versions "${required#GLIBC_}" le "$glibc" || { echo "Incompatible $required" >&2; exit 1; }
done
bash packaging/rust/deb-stage.sh "$work" "$root"
cat rust-ui/vendor/glutin-winit/LICENSE >>"$root/usr/share/doc/$name/copyright"
echo "debian$release 0.1.0-$rev" >"$root/usr/lib/$name/target"
(cd "$root"; find usr -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum >DEBIAN/md5sums)
version="0.1.0-${rev}+deb$release"
deps=$(sed "s/libc6 /libc6(>=$glibc) /;s/ /, /g;s/libc6(>=/libc6 (>= /" packaging/mint/rust.depends)
if (( release <= 11 )); then
    deps=${deps/libmpv2/libmpv1 (>= 0.29.1)}
    deps=${deps/pkexec/policykit-1}
    if [[ $release == 10 ]]; then deps=${deps/libgcc-s1/libgcc1}; fi
fi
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
 For Debian $release (amd64).
CONTROL
file="${name}_0.1.0-${rev}-debian${release}_amd64.deb"
dpkg-deb --root-owner-group -Zxz -z1 --build "$root" "$work/$file"
test "$(dpkg-deb -f "$work/$file" Version)" = "$version"
mv "$work/$file" "$out/"
(cd "$out"; sha256sum "$file" >"$file.sha256")
