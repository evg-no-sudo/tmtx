**English** · [Русский](QA-0.1.0-31.ru.md)

# TMTX 0.1.0-31 test report

[Download](../../README.md#download) · [Roadmap](../../ROADMAP.md)

## New messages while browsing history

- Used two test accounts in an encrypted group on an isolated Synapse server. On a virtual X11 display, sent a message in 0.1.0-30, restarted with the Mint 27 binary from 0.1.0-31 and sent another. The profile resumed without another sign-in and the Matrix device ID stayed the same.
- Entered a draft and scrolled up. The other account sent one message and then two more. The badge showed 1 and then 3 without moving the conversation. Clicking the number revealed all three messages, cleared the badge and kept the draft.
- Automated checks covered muted rooms, duplicate events, own messages, reactions, redactions, delayed decryption and the 99+ display. Tested clearing the badge both by scrolling to the bottom and by clicking it in the archive.

## Release checks

- Formatting and 167 tests passed, including three local networking tests run separately.
- Simulated installation and upgrade from 0.1.0-30 for all six DEB packages with APT. Verified launcher icons, package checksums and signatures. Checked the Debian binaries with each target system loader. Checked the Arch package metadata and compared its executable with the tested build.
- Tested startup and rendering on virtual X11 and Wayland displays with Ubuntu 24.04 and 26.04 libraries for Mint and Debian 10–13 libraries. This run did not cover full desktop sessions, physical GPUs or a live Arch installation. Debian 10 and 11 packages are for compatibility testing.
