#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
export PACKAGER="TMTX local test packages <build@tmtx.invalid>"
rel=${1:?Specify a new positive pkgrel}
[[ $rel =~ ^[1-9][0-9]*$ ]]
repo=$root/release/github
mkdir -p "$repo" deps
work=$(mktemp -d /tmp/tmtx-build.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
file=tmtx-1.0.0-$rel-x86_64.pkg.tar.zst
[[ ! -e "$repo/$file" ]] || { echo "Already built $file"; exit 1; }
args=()
if [[ -x deps/arch/usr/bin/makepkg ]]; then
 export PATH="$root/deps/arch/usr/bin:$PATH" LD_LIBRARY_PATH="$root/deps/arch/usr/lib/x86_64-linux-gnu" LIBRARY="$root/deps/arch/usr/share/makepkg"
 mkdir -p "$work/db"
 export TMTX_PACMAN_DIR="$work" PACMAN="$work/pacman-local"
 cat >"$PACMAN" <<'WRAP'
#!/usr/bin/env bash
exec pacman --config "$LIBRARY/../../../etc/pacman.conf" --dbpath "$TMTX_PACMAN_DIR/db" "$@"
WRAP
 chmod +x "$PACMAN"
 args=(--config "$root/deps/arch/etc/makepkg.conf" --nodeps)
fi
(cd release; sha256sum -c TMTX-CachyOS-KDE-x86_64.tar.gz.sha256)
cmp src/resources/icons/tmtx.svg packaging/arch/tmtx.svg
cp release/TMTX-CachyOS-KDE-x86_64.tar.gz packaging/arch/{tmtx.svg,tmtx.desktop,install,releases,dev.tmtx.update.policy} "$work/"
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$work/release.gpg"
cd "$work"
hashes=$(sha256sum TMTX-*.tar.gz tmtx.desktop tmtx.svg install releases release.gpg dev.tmtx.update.policy | awk '{printf "%s ",$1}')
sed "s/@REL@/$rel/;s/@HASHES@/$hashes/" "$root/packaging/arch/PKGBUILD.in" >PKGBUILD
PKGEXT=.pkg.tar.zst makepkg --noconfirm "${args[@]}"
if [[ -n ${TMTX_PACMAN_DIR:-} ]]; then
 "$PACMAN" -Qip "$file"
else
 pacman -Qip "$file"
fi
key=B0087791464AF8BD10BB8F571BD49CAAD78228ED
export GNUPGHOME="${TMTX_SIGN_HOME:-$root/.env.telematrix/sign}"
gpg --batch --local-user "$key" --detach-sign "$file"
gpgv --keyring "$work/release.gpg" "$file.sig" "$file"
sha256sum "$file" > "$file.sha256"
cp "$file" "$file.sig" "$file.sha256" "$repo/"
cp PKGBUILD "$repo/PKGBUILD-$rel"
cp "$root/packaging/arch/tmtx.asc" "$repo/"
echo "GitHub Releases tag v1.0.0-$rel: $repo/$file, $file.sig, $file.sha256"
