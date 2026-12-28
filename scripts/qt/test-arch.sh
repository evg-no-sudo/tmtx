#!/usr/bin/env bash
# No network, host keyring, desktop or host package database.
set -euo pipefail
cd "$(dirname "$0")/../.."
old=${1:-5}
new=${2:-6}
[[ $old =~ ^[0-9]+$ && $new =~ ^[0-9]+$ ]]
python3 packaging/test_releases.py
args=()
if [[ -x deps/arch/usr/bin/pacman ]]; then
 for exe in pacman vercmp bsdtar; do
   args+=(--ro-bind "$PWD/deps/arch/usr/bin/$exe" "/usr/bin/$exe")
 done
 args+=(--ro-bind "$PWD/deps/arch/usr/lib/x86_64-linux-gnu/libalpm.so.13" /usr/lib/libalpm.so.13)
else
 for exe in pacman vercmp bsdtar; do args+=(--symlink "/bin/$exe" "/usr/bin/$exe"); done
fi
libs=()
for lib in /usr/lib/python3.* /usr/lib/x86_64-linux-gnu; do
 if [[ -d "$lib" ]]; then libs+=(--symlink "/host/lib/${lib##*/}" "$lib"); fi
done
bwrap --unshare-all --uid 0 --gid 0 --die-with-parent --new-session --ro-bind /usr /host \
 --symlink host/bin /bin --symlink host/lib /lib --symlink host/lib64 /lib64 \
 --dir /usr/lib --symlink /bin/python3 /usr/bin/python3 --symlink /bin/gpg /usr/bin/gpg \
 --symlink /bin/gpgv /usr/bin/gpgv "${libs[@]}" "${args[@]}" \
 --dev /dev --proc /proc --tmpfs /tmp --tmpfs /var/tmp --tmpfs /etc --tmpfs /root \
 --clearenv --setenv HOME /root --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 \
 --ro-bind "$PWD/release/github" /packages --ro-bind "$PWD/packaging" /tests --chdir /tmp /bin/bash -eu -s -- "$old" "$new" <<'GUEST'
chmod 755 /usr/bin /usr/lib /usr
echo 'root:x:0:0:root:/root:/bin/sh' >/etc/passwd
echo 'root:x:0:' >/etc/group
mkdir -p /var/lib/pacman /var/log /var/cache/pacman/pkg
export GNUPGHOME=/tmp/keyring
mkdir -m700 "$GNUPGHOME"
gpg --no-autostart --batch --import /tests/arch/tmtx.asc
echo "B0087791464AF8BD10BB8F571BD49CAAD78228ED:6:" | gpg --batch --import-ownertrust
gpg --batch --check-trustdb
cat >/etc/pacman.conf <<CONF
[options]
Architecture = x86_64
GPGDir = /tmp/keyring
SigLevel = Required
LocalFileSigLevel = Required
CONF
old=/packages/tmtx-1.0.0-$1-x86_64.pkg.tar.zst
new=/packages/tmtx-1.0.0-$2-x86_64.pkg.tar.zst
# Dependencies are not under test in this empty root.
pacman -Q >/dev/null || true
bsdtar -xOf "$new" .PKGINFO | sed -n 's/^depend = //p' | while read -r dep; do
  folder=/var/lib/pacman/local/$dep-1-1
  mkdir -p "$folder"
  printf '%%NAME%%\n%s\n\n%%VERSION%%\n1-1\n\n%%ARCH%%\nx86_64\n' "$dep" > "$folder/desc"
  touch "$folder/files"
done
pacman -U --noconfirm "$old"
python3 -I /tests/test_releases.py "$new" >progress
tail -1 progress
cp bundle damaged
printf 'modified' >>damaged
if /usr/lib/tmtx/install "1.0.0-$2" <damaged; then exit 1; fi
if /usr/lib/tmtx/install "1.0.0-99999" <bundle; then exit 1; fi
test "$(pacman -Q tmtx)" = "tmtx 1.0.0-$1"
/usr/lib/tmtx/install "1.0.0-$2" <bundle
test "$(pacman -Q tmtx)" = "tmtx 1.0.0-$2"
if /usr/lib/tmtx/install "1.0.0-$2" <bundle; then exit 1; fi
pacman -Qkk tmtx
(cd /opt/tmtx; sha256sum --quiet -c SHA256SUMS)
echo 'OK: signed update, tampering rejected, version mismatch rejected, replay rejected'
GUEST
