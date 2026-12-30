#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
export PACKAGER="TMTX local test packages <build@tmtx.invalid>"
rel=${1:?Specify a new positive pkgrel}
[[ $rel =~ ^[1-9][0-9]*$ ]]
repo=${RUST_PKG_DIR:-$root/release/rust}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
file=tmtx-0.1.0-$rel-x86_64.pkg.tar.zst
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
cp "$repo/tmtx" rust-ui/icon.png packaging/mint/tmtx.desktop rust-ui/README.md rust-ui/README.ru.md rust-ui/LICENSE "$work/"
cat rust-ui/vendor/egui-winit/LICENSE-APACHE rust-ui/vendor/tinyasr/{ORIGIN.md,LICENSE,SILERO-LICENSE} >>"$work/LICENSE"
cp "$repo/tmtx-install" packaging/rust/dev.tmtx.update.policy "$work/"
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$work/release.gpg"
bash packaging/rust/icons.sh "$work/hicolor"
tar -C "$work" -cf "$work/hicolor.tar" hicolor
bash scripts/rust/build-speech-gpu.sh linux "$work"
gpu=()
if [[ -f $work/tmtx-speech-gpu ]]; then gpu=(tmtx-speech-gpu); fi
cd "$work"
hashes=$(sha256sum tmtx icon.png tmtx.desktop README.md README.ru.md LICENSE tmtx-install dev.tmtx.update.policy release.gpg hicolor.tar "${gpu[@]}" | awk '{printf "%s ",$1}')
sed "s/@GPU@/${gpu[*]}/;s/@REL@/$rel/;s/@HASHES@/$hashes/" "$root/packaging/arch/PKGBUILD.rust.in" >PKGBUILD
PKGEXT=.pkg.tar.zst makepkg --noconfirm "${args[@]}"
if [[ -n ${TMTX_PACMAN_DIR:-} ]]; then
 "$PACMAN" -Qip "$file"
else
 pacman -Qip "$file"
fi
bsdtar -xOf "$file" usr/bin/tmtx | cmp - tmtx
sha256sum "$file" > "$file.sha256"
cp "$file" "$file.sha256" "$repo/"
