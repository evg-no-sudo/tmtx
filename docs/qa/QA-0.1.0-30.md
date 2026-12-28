**English** · [Русский](QA-0.1.0-30.ru.md)

# TMTX 0.1.0-30 test report

[Download](../../README.md#download) · [Roadmap](../../ROADMAP.md)

## Returning to the latest message

- Tested scrolling up and jumping back with 30 and 500 messages. The floating arrow appears above the composer, disappears at the bottom and leaves the draft unchanged. Tested returning from the archive and navigating a long virtualized timeline.
- On a virtual X11 display with an isolated Synapse server, sent an encrypted message from 0.1.0-29 and resumed the saved profile in 0.1.0-30. The same Matrix device sent the next message without signing in again. After 15 events, scrolled up, clicked the arrow and checked that the last message and unsent draft were visible.

## Voice and transcription

- Exchanged voice messages with Element Desktop in encrypted direct and group chats during development. Used synthetic speech and virtual audio devices.
- Checked local transcription with Whisper Base and reuse of the downloaded model. Tested decoding 77-second Ogg, WebM, M4A, AAC, MP3, FLAC and WAV samples with FFmpeg. Checked damaged input, a missing decoder and the 15-minute limit.
- Physical microphones, Bluetooth and Whisper Small remain untested. Speech recognition can make mistakes.

## Build and installation

- Formatting and 165 tests passed, including three local networking tests run separately.
- Checked the six DEB packages against their target package lists with APT simulations for installation and upgrade from 0.1.0-29. Checked the Arch package metadata and binary, file checksums and signatures. Verified the Debian binaries with the respective system loaders and libraries.
- Launched demo windows on virtual X11 and Wayland displays with Ubuntu 24.04 and 26.04 libraries for Mint and Debian 10–13 libraries. This covers startup and rendering. Full desktop sessions, physical GPUs and a live Arch installation were outside this run. Debian 10 and 11 packages are for compatibility testing.
