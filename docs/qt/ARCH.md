**English** · [Русский](ARCH.ru.md)

# Install TMTX on Qt for Arch Linux and CachyOS

> On Arch and CachyOS the Qt package also uses the name `tmtx`. Version 0.1.0-29 replaces it. Install only one of these clients. See [switching to the current version](../../INSTALL.md).

For current packages see [TMTX](../../README.md#download). This page covers the [previous Qt version](QT.md) for KDE Plasma 6 on x86_64 Wayland. Use a test account. Qt shares its profile with TeleMatrix. Do not start both on the same profile.

## Install or upgrade from 1.0.0-4

Get the package, its .sig file and tmtx.asc from [v1.0.0-11](https://github.com/evg-no-sudo/tmtx/releases/tag/v1.0.0-11). Quit from the tray first. If you manually added a [tmtx] repository to pacman.conf, remove just that section.

```bash
gpg --show-keys --fingerprint tmtx.asc
```

Independently verify the key fingerprint B0087791464AF8BD10BB8F571BD49CAAD78228ED. Stop if it differs. Use a temporary keyring for installation.

```bash
(
  set -e
  pkg=tmtx-1.0.0-11-x86_64.pkg.tar.zst
  ring=$(sudo mktemp -d /var/tmp/tmtx-keyring.XXXXXXXX)
  trap 'sudo rm -rf -- "$ring"' EXIT
  sudo gpg --homedir "$ring" --batch --import tmtx.asc
  echo 'B0087791464AF8BD10BB8F571BD49CAAD78228ED:6:' | sudo gpg --homedir "$ring" --batch --import-ownertrust
  sudo gpg --homedir "$ring" --batch --verify "$pkg.sig" "$pkg"
  sudo pacman --gpgdir "$ring" -U "./$pkg"
)
```

Install missing dependencies through official distribution packages. A running Polkit agent is required for authorization. Start the app from the menu or run `tmtx` as a regular user.

## Updates

The Qt client checks GitHub after 15 seconds and every four hours afterwards. Settings control automatic downloads, notifications and beta releases. Confirm the update with the system Polkit agent. The installer verifies signatures again and checks the package name, architecture and version before invoking pacman. Run `pacman -Q tmtx` to see the revision.

## Build the Qt package

From the repository root on Mint 22.x with the Qt and Rust tools available, run the following commands.

```bash
bash scripts/qt/prepare-mint.sh
bash scripts/qt/prepare-kde-qt.sh
bash scripts/qt/build-kde.sh
bash scripts/qt/package-kde.sh
mkdir -p deps/arch
(cd deps/arch && apt-get download pacman-package-manager libalpm13t64 makepkg libarchive-tools && for f in *.deb; do dpkg-deb -x "$f" .; done)
```

Additional tools include Git, curl, a C++ compiler, 7z, GnuPG, Python 3, fakeroot, zstd, tar and bubblewrap. For a signed build the maintainer sets TMTX_SIGN_HOME and runs `bash scripts/qt/package-arch.sh 11`. The output is under release/github. Forks need their own signing key, fingerprint and repository address.

Qt uses tags such as v1.0.0-11. Include the package, signature, SHA-256, public key and corresponding source archive. Test release selection with `python3 packaging/test_releases.py`. Use `bash scripts/qt/test-arch.sh 9 11` with two local revisions for an isolated pacman check.
