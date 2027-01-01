**English** · [Русский](README.ru.md)

<p align="center">
  <img src="rust-ui/icon.png" width="88" height="88" alt="">
</p>

<h1 align="center">TMTX</h1>

<p align="center"><strong>A Matrix desktop client for Linux and Windows</strong><br>
Multiple Matrix accounts in one window. Encrypted chats, local search and offline voice transcription.</p>

<p align="center">
  <a href="#download"><strong>Download 0.1.0-39</strong></a> ·
  <a href="INSTALL.md">Linux</a> ·
  <a href="docs/windows.md">Windows</a> ·
  <a href="rust-ui/README.md">User guide</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="https://github.com/evg-no-sudo/tmtx/issues">Feedback</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/chat-dark.png">
  <img src="docs/chat-light.png" alt="TMTX showing the chat list and an encrypted group conversation about a weekend hike.">
</picture>

[Light theme](docs/chat-light.png) · [Dark theme](docs/chat-dark.png) · [Account switcher](docs/accounts.png)

## What's new in 0.1.0-39

- Browse the public directory of your homeserver from **Rooms** or **Ctrl+N**.
- Hover over **End-to-end encrypted** under the chat title to check for missing keys. The warning no longer takes up space above the conversation.
- Recovery shows the active account and distinguishes input errors from problems with the backup.

## Download

**Linux x86_64 · public beta.** On 0.1.0-29 or later, use **Settings → Updates** to keep your profile. On 0.1.0-28 or earlier, [install manually](INSTALL.md) and sign in again. Have a trusted device or recovery key ready.

| Platform | Package 0.1.0-39 |
| --- | --- |
| Windows 10 and 11 x64 · testing | [Installer][setup] · [Portable ZIP][zip] |
| Linux Mint 22.x, including 22.3 | [DEB · Ubuntu 24.04][mint22] |
| Linux Mint 27 | [DEB · Ubuntu 26.04][mint27] |
| Debian 12 and 13 | [Debian 12][deb12] · [Debian 13][deb13] |
| Arch Linux and CachyOS | [pkg.tar.zst][arch] |
| Debian 10 and 11 · compatibility testing | [Debian 10][deb10] · [Debian 11][deb11] |

**[Windows 10 and 11 x64](docs/windows.md) · test builds.** The installed app supports in-app updates. Update the ZIP manually. Both downloads have detached GPG signatures. The app and installer lack Authenticode signatures.

[Verify and install on Linux](INSTALL.md) · [Release notes and signatures](https://github.com/evg-no-sudo/tmtx/releases/tag/tmtx-v0.1.0-39) · [Test report](docs/qa/QA-0.1.0-39.md)

## Get started

TMTX follows your system language. Choose English, Russian, German, Spanish or French on the sign-in screen or in Settings. You can set the speech recognition language independently.

1. Open **TMTX**. Enter your Matrix homeserver's HTTPS address, username and password. To try the interface without an account, run `tmtx --demo`.
2. Verify this device from a trusted session or enter a recovery key. History loads in the background. Older messages require the corresponding room keys.
3. Pick a chat or press **Ctrl+N** to find someone by name or Matrix ID. You can also create a room, invite people and set history access.

Open **Rooms → Public rooms** or **Ctrl+N → Public rooms** to browse the current account’s homeserver directory. Search by name, address or topic, then select a room to review it before joining. Membership is visible to other participants. Only end-to-end encrypted chats appear in TMTX, even if you join an unencrypted room.

## Everyday use

- **Switch accounts.** Click your avatar and check the homeserver in the Matrix ID. Signing out of one account leaves the others connected.
- **Mentions.** Type `@` and part of a name or Matrix ID. Click a room member or use the arrow keys and Enter. You can mention several people in one message.
- **Chats and spaces.** Browse encrypted rooms you have joined. Pin favorites and filter by unread notifications.
- **Offline messages.** Keep writing after the first sync. A clock means the message is waiting, ✓ means the server accepted it, and ✓✓ means at least one other participant sent a public read receipt. Saved sessions keep the queue across restarts.
- **Search and history.** Press `Ctrl+F` for one chat or `Ctrl+Shift+F` for selected chats. Search runs locally on downloaded messages. Load the full available history of a room on demand. While you scroll through history, the down arrow counts new messages, even in muted rooms. Click it to return to the latest message without losing your draft.
- **Messages and media.** Reply, forward, edit, react and use Markdown or spoilers. Click the paperclip to choose files or paste them with `Ctrl+V`. Play audio and video in the conversation.
- **Voice messages.** Hold the microphone to record. Click the waveform icon with an **A** to read the transcript. The text appears below the recording and stays out of the chat.
- **Desktop integration.** Choose from six palettes in light and dark modes. Get notifications without message text and see the unread count in the tray.

## Before you sign in

**Privacy.** Read receipts are public by default. To change this, go to Settings → Notifications → Share read receipts. Reactions are sent in the clear. The server sees the sender, emoji and target event ID.

**Beta limits.** Closing a temporary session discards unsent messages. Browser calls through MatrixRTC and Element Classic are experimental. For an initial trial, use a test account. Keep your recovery key and access to a trusted device.

## Project

- [User guide](rust-ui/README.md) · [Roadmap and known issues](ROADMAP.md) · [Building and contributing](CONTRIBUTING.md)
- TMTX uses eframe and the Matrix Rust SDK. [GPL-3.0-or-later](rust-ui/LICENSE) · [Third-party components](rust-ui/README.md#third-party-components)

[mint22]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-ubuntu24.04_amd64.deb
[mint27]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-ubuntu26.04_amd64.deb
[deb12]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-debian12_amd64.deb
[deb13]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-debian13_amd64.deb
[deb10]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-debian10_amd64.deb
[deb11]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx_0.1.0-39-debian11_amd64.deb
[arch]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx-0.1.0-39-x86_64.pkg.tar.zst
[setup]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx-0.1.0-39-windows-x64.exe
[zip]: https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-39/tmtx-0.1.0-39-windows-x64.zip
