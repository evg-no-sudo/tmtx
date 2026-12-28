**English** · [Русский](README.ru.md)

<p align="center">
  <img src="rust-ui/icon.png" width="88" height="88" alt="">
</p>

<h1 align="center">TMTX</h1>

<p align="center"><strong>A Matrix desktop client for Linux</strong><br>
Encrypted chats, local search and a message queue that keeps working offline.</p>

<p align="center">
  <a href="#download"><strong>Download 0.1.0-28</strong></a> ·
  <a href="INSTALL.md">Installation</a> ·
  <a href="rust-ui/README.md">User guide</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="https://github.com/evg-no-sudo/tmtx/issues">Feedback</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/chat-dark.png">
  <img src="docs/chat-light.png" alt="TMTX showing the chat list and an encrypted group conversation about a weekend hike.">
</picture>

[Light theme](docs/chat-light.png) · [Dark theme](docs/chat-dark.png) · Screenshots from 0.1.0-27 with test accounts

## Download

**TMTX is in public beta.** The current desktop client is written in Rust. If you already have it installed, use the built-in updater. Your profile and preferences stay in place. The package keeps its existing name, `tmtx-rust-preview`.

| Linux x86_64 | Package 0.1.0-28 |
| --- | --- |
| Linux Mint 22.x, including 22.3 | [DEB · Ubuntu 24.04][mint22] |
| Linux Mint 27 | [DEB · Ubuntu 26.04][mint27] |
| Debian 12 and 13 | [Debian 12][deb12] · [Debian 13][deb13] |
| Arch Linux and CachyOS | [pkg.tar.zst][arch] |
| Debian 10 and 11 · compatibility testing | [Debian 10][deb10] · [Debian 11][deb11] |

[Verify and install](INSTALL.md) · [Release notes and signatures](https://github.com/evg-no-sudo/tmtx/releases/tag/rust-v0.1.0-28) · [Test report](docs/qa/QA-0.1.0-28.md)

## Get started

1. Open **TMTX**. Enter your Matrix homeserver's HTTPS address, username and password. To try the interface without an account, run `tmtx-rust-preview --demo`.
2. Verify this device from a trusted session or enter a recovery key. History loads in the background. Older messages require the corresponding room keys.
3. Pick a chat or press **Ctrl+N** to find someone by name or Matrix ID. You can also create a room, invite people and set history access.

## Everyday use

- **Chats and spaces.** Browse encrypted rooms you have joined. Pin favorites and filter by unread notifications.
- **Offline messages.** Keep writing after the first sync. A clock means the message is waiting, ✓ means the server accepted it, and ✓✓ means at least one other participant sent a public read receipt. Saved sessions keep the queue across restarts.
- **Search and history.** Press `Ctrl+F` for one chat or `Ctrl+Shift+F` for selected chats. Search runs locally on downloaded messages. Load the full available history of a room on demand.
- **Messages and media.** Reply, forward, edit, react and use Markdown or spoilers. Paste screenshots and files with `Ctrl+V`. Play audio and video in the conversation.
- **Desktop integration.** Choose from six palettes in light and dark modes. Get notifications without message text and see the unread count in the tray.

## Before you sign in

**Privacy.** Read receipts are public by default. To change this, go to Settings → Notifications → Share read receipts («Делиться отметками прочтения»). Reactions are sent in the clear. The server sees the sender, emoji and target event ID.

**Beta limits.** TMTX supports one saved profile. Closing a temporary session discards unsent messages. Browser calls through MatrixRTC and Element Classic are experimental. For an initial trial, use a test account. Keep your recovery key and access to a trusted device.

## Project

- [User guide](rust-ui/README.md) · [Roadmap and known issues](ROADMAP.md) · [Building and contributing](CONTRIBUTING.md)
- The [previous Qt client](docs/qt/QT.md) is based on [TeleMatrix](https://github.com/gecka/TeleMatrix). You can keep both clients installed with separate profiles. See [importing keys from Qt and Element Desktop](rust-ui/README.md#import-keys-from-qt-or-element-desktop).
- TMTX uses eframe and the Matrix Rust SDK. [GPL-3.0-or-later](rust-ui/LICENSE) · [Third-party components](rust-ui/README.md#third-party-components) · [Qt notices](src/THIRD_PARTY_NOTICES.md)

[mint22]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-ubuntu24.04_amd64.deb
[mint27]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-ubuntu26.04_amd64.deb
[deb12]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian12_amd64.deb
[deb13]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian13_amd64.deb
[deb10]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian10_amd64.deb
[deb11]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian11_amd64.deb
[arch]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview-0.1.0-28-x86_64.pkg.tar.zst
