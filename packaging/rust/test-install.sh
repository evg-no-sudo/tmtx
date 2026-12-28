#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
rev=${1:?revision}
[[ $rev =~ ^([2-9]|[1-9][0-9]+)$ ]]
targets=(arch 24.04 26.04)
if ((rev >= 25)); then targets+=(debian10 debian11 debian12 debian13); fi
for target in "${targets[@]}"; do
args=()
if [[ $target == arch ]]; then
 for exe in pacman vercmp bsdtar; do
   args+=(--ro-bind "$PWD/deps/arch/usr/bin/$exe" "/usr/bin/$exe")
 done
 args+=(--ro-bind "$PWD/deps/arch/usr/lib/x86_64-linux-gnu/libalpm.so.13" /usr/lib/libalpm.so.13)
fi
bwrap --unshare-all --uid 0 --gid 0 --die-with-parent --new-session --ro-bind /usr /host \
 --symlink host/bin /bin --symlink host/lib /lib --symlink host/lib64 /lib64 \
 --dir /usr/lib --symlink /host/lib/x86_64-linux-gnu /usr/lib/x86_64-linux-gnu --symlink /host/lib/apt /usr/lib/apt \
 --symlink /host/lib/dpkg /usr/lib/dpkg --symlink /host/lib/python3.12 /usr/lib/python3.12 "${args[@]}" \
 --dev /dev --proc /proc --tmpfs /tmp --tmpfs /var/tmp --tmpfs /etc --tmpfs /root \
 --clearenv --setenv HOME /root --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 \
 --ro-bind "$PWD/release/rust" /packages --ro-bind "$PWD/packaging" /tests --chdir /tmp /bin/bash -eu -s -- "$target" "$rev" <<'GUEST'
target=$1
rev=$2
name=tmtx-rust-preview
old=0.1.0-$((rev-1))
v=0.1.0-$rev
dir=/usr/lib/$name
mkdir -p "$dir" /usr/bin /var/log /var/cache /usr/share
ln -s /host/share/dpkg /usr/share/dpkg
ln -s /host/sbin /usr/sbin
ln -s /usr/sbin /sbin
for exe in gpg gpgv apt-get dpkg dpkg-deb dpkg-query tar sed gzip xz zstd bash sh rm mv cat mkdir ls grep find sort head tail unlink uname readlink touch chmod chown ln env expr; do ln -s /bin/$exe /usr/bin/$exe; done
chmod 755 /usr/bin /usr/lib /usr
echo 'root:x:0:0:root:/root:/bin/sh' >/etc/passwd
echo 'root:x:0:' >/etc/group
echo "$target $old" >"$dir/target"
gpg --batch --dearmor </tests/arch/tmtx.asc >"$dir/release.gpg"
mkdir -p previous expected
if [[ $target == arch ]]; then
    pkg=/packages/$name-$v-x86_64.pkg.tar.zst
    mkdir -p /var/lib/pacman /var/cache/pacman/pkg
    printf '[options]\nArchitecture = x86_64\nSigLevel = Required\nLocalFileSigLevel = Required\n' >/etc/pacman.conf
    pacman -Q >/dev/null || true
    stub(){
        folder=/var/lib/pacman/local/$1-$2
        mkdir -p "$folder"
        printf '%%NAME%%\n%s\n\n%%VERSION%%\n%s\n\n%%ARCH%%\nx86_64\n' "$1" "$2" >"$folder/desc"
        touch "$folder/files"
    }
    for dep in $(bsdtar -xOf "$pkg" .PKGINFO |sed -n 's/^depend = //p'); do stub "$dep" 1-1; done
    stub "$name" "$old"
    printf '%%FILES%%\nusr/lib/%s/target\nusr/lib/%s/release.gpg\n' "$name" "$name" >"$folder/files"
else
    variant=ubuntu$target
    suffix=$variant
    mpv=libmpv2
    if [[ $target == debian* ]]; then
        variant=$target
        suffix=deb${target#debian}
        if [[ $target == debian1[01] ]]; then mpv=libmpv1; fi
    fi
    pkg=/packages/${name}_$v-${variant}_amd64.deb
    mkdir -p /var/lib/dpkg/{info,updates,triggers} /var/lib/apt/lists/partial /etc/apt/{sources.list.d,apt.conf.d} /var/cache/apt/archives/partial /var/log/apt /etc/apt/preferences.d
    # A missing dependency and its own dependency must come from APT.
    # This file-only repository exists solely inside the offline namespace.
    mkdir -p /tmp/repo
    for package in "$mpv" tmtx-test-codec; do
        mkdir -p "/tmp/$package/DEBIAN"
        control="/tmp/$package/DEBIAN/control"
        printf 'Package: %s\nVersion: 1\nArchitecture: amd64\nDescription: fixture\nMaintainer: Test <test@example.invalid>\n' "$package" >"$control"
        if [[ $package == "$mpv" ]]; then echo "Depends: tmtx-test-codec" >>"$control"; fi
        dpkg-deb --build "/tmp/$package" "/tmp/repo/$package.deb"
    done
    python3 - <<'PY'
from pathlib import Path
import hashlib
repo = Path('/tmp/repo')
with (repo / 'Packages').open('w') as index:
    for package in repo.glob('*.deb'):
        index.write((Path('/tmp') / package.stem / 'DEBIAN/control').read_text())
        data = package.read_bytes()
        index.write(f'Filename: ./{package.name}\nSize: {len(data)}\nSHA256: {hashlib.sha256(data).hexdigest()}\n\n')
PY
    echo 'deb [trusted=yes] file:/tmp/repo ./' >/etc/apt/sources.list
    apt-get update
    for dep in $(cat /tests/mint/rust.depends) policykit-1 libgcc1 "$name"; do
        if [[ $dep == "$mpv" ]]; then continue; fi
        ver=99
        if [[ $dep == "$name" ]]; then ver="$old+$suffix"; fi
        printf 'Package: %s\nStatus: install ok installed\nVersion: %s\nArchitecture: amd64\nDescription: fixture\nMaintainer: Test <test@example.invalid>\n\n' "$dep" "$ver" >>/var/lib/dpkg/status
        touch "/var/lib/dpkg/info/$dep.list"
    done
fi
# Exercise the previously shipped installer, including its pinned release key.
previous=${pkg/$v/$old}
unpack(){
    gpgv --keyring "$dir/release.gpg" "$1.sig" "$1"
    if [[ $target == arch ]]; then
        bsdtar -xf "$1" -C "$2"
    else
        dpkg-deb -x "$1" "$2"
    fi
}
unpack "$pkg" expected
if [[ -f $previous ]]; then
    unpack "$previous" previous
    cmp "previous$dir/target" "$dir/target"
    cp "previous$dir/release.gpg" "$dir/"
    cp "previous$dir/install" /tmp/install
    echo "Testing installed helper from $old for $target"
else
    cp "expected$dir/install" /tmp/install
fi
python3 - "$pkg" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1])
sig=Path(str(p)+'.sig').read_bytes()
Path("bundle").write_bytes(len(sig).to_bytes(4,"big")+sig+p.read_bytes())
PY
cp bundle bad
echo 'altered' >>bad
if /tmp/install "$v" < bad; then exit 1; fi
if /tmp/install "0.1.0-999" <bundle; then exit 1; fi
/tmp/install "$v" <bundle
if [[ $target != arch ]]; then
    for dep in "$mpv" tmtx-test-codec; do
        test "$(dpkg-query -W -f='${Status}' "$dep")" = 'install ok installed'
    done
fi
if /tmp/install "$v" <bundle; then exit 1; fi
cmp "/usr/bin/$name" "expected/usr/bin/$name"
cmp "$dir/install" "expected$dir/install"
if ((rev >= 28)); then
    grep -Fx 'Name=TMTX' "/usr/share/applications/$name.desktop"
    for doc in README.md README.ru.md; do
        test -s "/usr/share/doc/$name/$doc"
    done
fi
test "$(cat "$dir/target")" = "$target $v"
echo "PASS $target install, signature, mismatched version, replay"
GUEST
done
