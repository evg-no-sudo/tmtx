**English** · [Русский](INSTALL.ru.md)

# Install TMTX on Linux

[Windows 10 and 11](docs/windows.md) · [Choose a package](README.md#download) · [User guide](rust-ui/README.md) · [Known issues](ROADMAP.md)

The package, command and window identifier are all `tmtx`. Look for **TMTX** in the application menu. Packages target Linux x86_64.

## Updating from 0.1.0-29 or later

Check for updates in **Settings → Updates**. The package name remains `tmtx` and your profile stays in place.

Stay signed in when updating from 0.1.0-37. TMTX keeps the original profile in place. Our Linux upgrade test confirmed that the Matrix device ID stayed the same. After the update, click the avatar above Settings to [add another account](rust-ui/README.md#multiple-accounts).

For [voice transcription](rust-ui/README.md#voice-messages), TMTX reuses an existing TinyASR pack. If you previously used only Whisper, approve the 37.4 MiB TinyASR download on first transcription. Recording and playback work without a model.

## Switching from 0.1.0-28 or earlier

Install 0.1.0-40 manually once. The previous updater does not offer the new package name. Wait for pending messages to send and check that you have a recovery key or trusted device. Quit from the tray without signing out or deleting your old profile.

The package manager will propose removing the old `tmtx-rust-preview` package if installed. Review the transaction before confirming.

TMTX uses `~/.local/share/tmtx`, `~/.config/tmtx` (or `$XDG_CONFIG_HOME/tmtx`) and a separate keyring entry. The app leaves previous data in place without migrating it. Sign in again, verify the device and review your privacy settings. A new profile shares read receipts by default.

## 1. Download your package

Get the package and matching `.sig` file from [release 0.1.0-40](https://github.com/evg-no-sudo/tmtx/releases/tag/tmtx-v0.1.0-40). Check `cat /etc/os-release` if unsure of your distribution version.

- **Mint 22.x** uses `ubuntu24.04`. **Mint 27** uses `ubuntu26.04`.
- **Debian** uses a separate build per major version. For example, choose `debian12` for Debian 12. Install the matching DEB manually after a distribution upgrade. Debian 10 and 11 packages are for compatibility testing. Use X11 on Plasma 5.14.
- **Arch Linux and CachyOS** share the `.pkg.tar.zst` package.

## 2. Verify the signature

Save the [project public key](https://raw.githubusercontent.com/evg-no-sudo/tmtx/tmtx-v0.1.0-40/packaging/arch/tmtx.asc) as `tmtx.asc` in your download directory. Open a terminal there. Replace the filename below with the one you downloaded. The example uses Mint 22.3.

```bash
pkg=tmtx_0.1.0-40-ubuntu24.04_amd64.deb
gpg --show-keys --fingerprint tmtx.asc
```

Confirm the fingerprint independently. For 0.1.0-40 it is `B008 7791 464A F8BD 10BB  8F57 1BD4 9CAA D782 28ED`. Stop on a mismatch. In the same terminal, verify the signature with a temporary keyring.

```bash
(
  set -e
  keydir=$(mktemp -d)
  trap 'rm -f "$keydir/tmtx.gpg" && rmdir "$keydir"' EXIT
  gpg --batch --dearmor -o "$keydir/tmtx.gpg" tmtx.asc
  gpgv --keyring "$keydir/tmtx.gpg" "$pkg.sig" "$pkg"
)
```

Continue only if verification succeeds. [SHA-256 checksums](https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-40/SHA256SUMS-0.1.0-40) are also available.

## 3. Install and launch

Quit any running instance from the tray. In the same terminal, use the command for your distribution.

### Linux Mint and Debian

APT installs required dependencies, including the media playback library, from your configured repositories.

```bash
sudo apt install "./$pkg"
```

### Arch Linux and CachyOS

Check that `pkg` points to the verified `.pkg.tar.zst` file.

```bash
sudo pacman -U "./$pkg"
```

### First launch

Start **TMTX** from the menu or run `tmtx`. Unlock the system keyring to save a session. Choose **Advanced options → Temporary session** for a temporary one.

Keep a trusted device available. [Verify the session or use your recovery key](rust-ui/README.md#verify-a-device-and-restore-keys).

## Future updates

At startup, TMTX checks GitHub for releases. The updater selects the installed package variant and verifies its signature. After installation, choose **Restart** or **Later**. If your version does not offer a restart, choose **Quit** from the tray and open TMTX again.
