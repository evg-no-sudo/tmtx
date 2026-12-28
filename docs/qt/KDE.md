**English** · [Русский](KDE.ru.md)

# TMTX on Qt for KDE Plasma 6 and Wayland

These notes cover the [previous Qt client](QT.md) and its local x86_64 archive for CachyOS. For current packages see [TMTX](../../README.md#download).

Use a test account. The virtual display test did not cover Plasma Wayland. The `wayland.sh` launcher selects the graphics backend and runs with normal access to the profile, network and desktop services.

The Release archive includes Qt 6.12.1, the native Wayland plugin, WebP, FFmpeg and OpenSSL 3. It was built on Mint against Qt 6.10.1 headers. The app directly uses FFmpeg 7.1.6 while the multimedia plugin uses its own version. Simultaneous playback was not checked. Required system components include glibc, libstdc++, D-Bus, libglvnd, fontconfig, PulseAudio, libxkbcommon and Wayland. Pacman does not update libraries bundled inside the archive.

After extraction run `sha256sum -c SHA256SUMS` to check for corruption. The local archive has no separate signature. Its executable is `TMTX`. It shares the TeleMatrix data directory and secret collection. Never open one profile concurrently in both clients.

## Key storage

Use KWallet with Secret Service on Plasma or a compatible provider such as GNOME Keyring with its secrets component. Enable one provider per session. TMTX checks availability over D-Bus and uses the TeleMatrix collection where no default alias exists. Preserve the old wallet when switching desktops. Without Secret Service, use the local store with a master password. Store the separate Matrix recovery key away from this computer.

## Battery measurements

Use a test account, fixed brightness, refresh rate, power profile and network. Wait for sync, key recovery and indexing to finish. The bundled `power-check.py` reads BAT0 and process counters from `/proc` every five seconds for 15 minutes by default. For another battery use `--battery` with the appropriate path under `/sys/class/power_supply`. The battery must expose status, power_now and energy_now. Discard charging or suspended runs.

Run `python3 power-check.py baseline.csv` with both clients closed. Then measure each separately with its main process ID, for example `python3 power-check.py open.csv --pid 12345`. Use different filenames for visible, minimized and tray runs. Compare whole-system watts against the nearest baseline.

CSV data include time, power, charge, CPU time deltas, PSS, disk I/O, context switches and unavailable counters. Short-lived processes can be missed. The script does not record command lines or messages.
