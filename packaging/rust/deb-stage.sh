#!/usr/bin/env bash
# Common package contents for Mint, Ubuntu and Debian.
set -euo pipefail
binaries=${1:?directory with the two ELF binaries}
root=${2:?package staging directory}
name=tmtx
install -Dm755 "$binaries/$name" "$root/usr/bin/$name"
install -Dm644 rust-ui/README.md "$root/usr/share/doc/$name/README.md"
install -Dm644 rust-ui/README.ru.md "$root/usr/share/doc/$name/README.ru.md"
install -Dm644 rust-ui/LICENSE "$root/usr/share/doc/$name/copyright"
cat rust-ui/vendor/egui-winit/LICENSE-APACHE rust-ui/vendor/tinyasr/{ORIGIN.md,LICENSE,SILERO-LICENSE} >>"$root/usr/share/doc/$name/copyright"
desktop-file-validate "packaging/mint/$name.desktop"
install -Dm644 "packaging/mint/$name.desktop" "$root/usr/share/applications/$name.desktop"
bash packaging/rust/icons.sh "$root/usr/share/icons/hicolor"
install -Dm644 rust-ui/icon.png "$root/usr/share/pixmaps/$name.png"
bash scripts/rust/build-speech-gpu.sh linux "$root/usr/lib/$name"
install -Dm755 "$binaries/tmtx-install" "$root/usr/lib/$name/install"
install -Dm644 packaging/rust/dev.tmtx.update.policy "$root/usr/share/polkit-1/actions/dev.tmtx.update.policy"
gpg --batch --dearmor <packaging/arch/tmtx.asc >"$root/usr/lib/$name/release.gpg"
mkdir "$root/DEBIAN"
chmod -R go-w "$root"
