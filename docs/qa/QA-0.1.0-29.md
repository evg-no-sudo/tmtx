**English** · [Русский](QA-0.1.0-29.ru.md)

# TMTX 0.1.0-29 release checks

## Switching to the new package

[Install manually](../../INSTALL.md) and sign in again. The updater in 0.1.0-28 only accepts packages named `tmtx-rust-preview`.

- In an isolated home directory with a test keyring and local Synapse server, we saved a session in 0.1.0-28 and disabled public read receipts. Version 0.1.0-29 asked for credentials and created a separate Matrix device. Public receipts were enabled by default.
- After restarting 0.1.0-29, the new device resumed its session, received an encrypted message and sent a public receipt. The previous profile's file sizes and modification times and its keyring secret remained unchanged.
- In six APT simulations with the old package registered as installed, the only package scheduled for removal was `tmtx-rust-preview`.

## Build and installation

- Formatting checks and 150 tests passed, including three loopback tests run separately.
- Verified package metadata, target identifiers, binary hardening, SHA-256 checksums and detached signatures for seven x86_64 builds covering Mint 22.x, Mint 27, Debian 10–13 and Arch Linux/CachyOS.
- Tested the new signed updater on all seven targets in isolated package environments with test keys. It installed a valid update and rejected a version mismatch and a replay. These checks simulated an earlier `tmtx` package to exercise future updates within the new channel.
- Checked the launcher and icon with Mint-Y for all six DEBs. Tested startup on virtual X11 and Wayland displays using the Ubuntu 24.04 and 26.04 bases.

The tests did not cover replacing the older Qt client on a physical Arch system or approving an update through a live desktop Polkit prompt.
