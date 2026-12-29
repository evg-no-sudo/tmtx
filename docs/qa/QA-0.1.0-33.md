**English** · [Русский](QA-0.1.0-33.ru.md)

# TMTX 0.1.0-33 test report

[Download](../../README.md#download) · [Roadmap](../../ROADMAP.md)

## Saved sessions

With the same saved profile and backup on an isolated Synapse server, 0.1.0-32 made six room key download requests after restart. Version 0.1.0-33 made zero during the same observation period. Sync continued and the Matrix device ID stayed the same. Automated tests also covered missing keys and new verification.

## Updates

A local test server supplied a signed Mint 27 package to the new updater. The test exercised download progress, signature verification, the restart dialog and relaunch. A test helper simulated system installation. No system packages were replaced. Automated tests covered cancellation and failures.

## Release checks

- Formatting and 175 tests passed, including three local networking tests.
- Verified checksums and signatures for all seven packages using the release key shipped with 0.1.0-32. Simulated installation and upgrade from 0.1.0-32 with APT for all six DEB packages.
- Checked the Debian binaries with their target loaders. Verified demo startup and rendering on virtual X11 and Wayland displays with Ubuntu 24.04 and 26.04 libraries for Mint and Debian 10–13 libraries. For Arch and CachyOS, checked package metadata and compared the executable with the tested build.
- This run did not cover physical GPUs, full desktop sessions or an installed Arch system. Debian 10 and 11 packages are for compatibility testing.
