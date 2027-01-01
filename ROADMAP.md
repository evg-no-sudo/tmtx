**English** · [Русский](ROADMAP.ru.md)

# TMTX roadmap

[Download](README.md#download) · [User guide](rust-ui/README.md) · [Report an issue](https://github.com/evg-no-sudo/tmtx/issues)

**[0.1.0-40](docs/qa/QA-0.1.0-40.md) · Linux public beta and Windows 10 and 11 test builds.** On Cinnamon Wayland, the window menu stays open after a quick right-click on the title bar. This works in both normal and maximized windows.

[Release checks](#release-checks) · [Switching accounts](rust-ui/README.md#multiple-accounts) · [Speech settings](rust-ui/README.md#voice-messages)

## Next checks

| Area | Verified in builds 38 and 39 | Next test |
| --- | --- | --- |
| Public rooms | On Linux we browsed a Synapse directory, searched in Cyrillic, joined a room and reopened it. | Check large directories and servers that limit directory access on Windows and Linux. |
| Accounts | On Linux, two accounts with the same username on different homeservers exchanged encrypted messages with their respective peers. Windows tests covered profile storage and switching. | Repeat the two-server chat on Windows 10 and 11. Disconnect one server, send from both accounts and restart the app. |
| Notifications | A background account received a message and its badge updated while another account was open. | Compare the switcher, avatar and tray counts after reading a chat, muting a room and signing out of one account. |
| Voice | Tested the first download, reuse and offline transcription. Measured word errors on 16 Russian clips on Linux. The English check used one short recording. | Compare automatic and manual language selection on noisy, conversational speech on both platforms. Interrupt the model download and retry. |

**Acceptance checks.** The second account stays online when the first server goes down. After reconnection, each queued message arrives once from the right account. Reading one account leaves the other account’s notifications intact. Once installed, TinyASR works offline across account switches without another download.

## Window behavior, input and devices

- [ ] Check built-in microphones, Bluetooth headsets, input switching and denied microphone access.
- [ ] Fix the 29-pixel downward shift when restoring a window from the tray on Plasma 5.14 and 5.27 under X11. Plasma 5.14 also shifted it right by four pixels.
- [ ] Check typing immediately after Enter, layout switching, multiline paste and search in Cinnamon and Plasma on X11 and Wayland.
- [ ] Test panel restarts, missing tray support, notification counts at the end of a conversation and when browsing older history.
- [ ] Check XWayland fallback on older KWin without `xdg_wm_base`. Use X11 for Plasma 5.14 for now.

**Acceptance checks.** Repeat ten hide and restore cycles in normal and maximized states, at different scales and with two displays. Windows remain accessible, position is preserved on X11 and typing works immediately after sending. Unread counts follow Matrix notifications. Background history loads leave counts intact.

## History, keys and delivery

- [ ] Compare fresh sign-ins with Element Desktop and Web. Test verification from another device, recovery keys, passphrases, late keys and quitting during recovery.
- [ ] Test locked keyrings, KWallet, a full disk and profile backup, migration and rollback.
- [ ] Interrupt connections before and after server acknowledgement. Compare ordering, retries and receipts with Element in both directions, for direct and group chats.
- [ ] Measure scrolling with long image-heavy conversations. Test search during indexing, edits and deletions across restarts and nested spaces.

**Acceptance checks.** Given the same keys and server access, the same history opens as in Element after one recovery step. Restarts preserve queued messages without duplication. Loading older pages keeps the scroll position and search results stable.

## Element compatibility

- [ ] Test MP4, Ogg/Opus, voice messages, long names and large files in both directions. Check seeking, audio output changes, cancellation and retries after disconnection.
- [ ] Compare links, quotes, Markdown, replies, edits and forwards. Check keyboard navigation and readability in light and dark themes.
- [ ] Test MatrixRTC groups and Element Classic direct calls across networks, including TURN, denied camera permissions, microphone switching and rejoining.

**Acceptance checks.** Unconverted downloads match originals, both clients display readable formatting, and each configuration lists known call limitations.

## Stable Linux release criteria

- [ ] Publish a tested distribution, desktop and display protocol matrix. Define support boundaries for older systems.
- [ ] Test menu launch, session persistence, signed APT and pacman upgrades with Polkit and rollback on clean installations.
- [ ] Review dependencies, signing key expiry, idle power use and memory.
- [ ] Resolve critical message, key and profile loss issues and repeat the checks above.

## Longer term

**Stickers and custom emoji.** Test interoperability across clients and homeservers before defining server requirements and pack management.

**Windows.** Test an in-place upgrade of the [x64 installer edition](docs/windows.md) with multiple saved sessions and check physical audio devices.

Priorities may change. The stable Linux release does not depend on stickers or Windows.

## Release checks

Each row describes the indicated release. Engine selection and GPU acceleration apply to older versions.

| Release | Result | Scope |
| --- | --- | --- |
| [0.1.0-40](docs/qa/QA-0.1.0-40.md) | Window menu on Cinnamon Wayland. | Checked short and repeated clicks, dismissal and restoring the window size. |
| [0.1.0-39](docs/qa/QA-0.1.0-39.md) | Public room directory, encryption tooltips and more specific recovery errors. | Tested the directory with Synapse on Linux. Windows checks covered compilation and packaging. |
| [0.1.0-38](docs/qa/QA-0.1.0-38.md) | Multiple accounts and local Russian and English transcription with TinyASR. | Two homeservers and device identity across an upgrade on Linux. Eight checks passed on each of Windows 10 and 11, including offline transcription. |
| [0.1.0-37](docs/qa/QA-0.1.0-37.md) | TinyASR for local Russian transcription. | Compared [word errors, time and memory](docs/qa/speech-ru.md) on Linux and Windows 10 and 11. |
| [0.1.0-36](docs/qa/QA-0.1.0-36.md) | Floating message field with attachment and emoji controls inside. | Checked multiline paste, button alignment and sending in narrow and wide windows. |
| [0.1.0-35](docs/qa/QA-0.1.0-35.md) | Stable scrolling as images load and automatic GPU or CPU selection for local transcription. | Checked text position in 35- and 500-message chats, Intel Arc A380 acceleration and CPU fallback on Linux. |
| [0.1.0-34](docs/qa/QA-0.1.0-34.md) | Display names, scrolling after a reaction and Enter to send attachments. | Tested receipt and reaction menus, draft retention and scroll position in short and long chats. |
| [0.1.0-33](docs/qa/QA-0.1.0-33.md) | Track update progress and choose when to restart. Saved sessions skip repeated full key recovery. | Checked restart with a signed package and compared key requests on a local Synapse server. |
| [0.1.0-32](docs/qa/QA-0.1.0-32.md) | Mention room members with `@` and search by name or Matrix ID. | Mouse and keyboard selection, multiple mentions and delivery between TMTX clients in an encrypted room. |
| [0.1.0-31](docs/qa/QA-0.1.0-31.md) | The jump button counts new messages while you browse history. | Checked encrypted chat, muted notifications, redactions and returning from the archive. |
| [0.1.0-30](docs/qa/QA-0.1.0-30.md) | Jump to the latest message, record voice messages, transcribe locally and choose from five interface languages. | Checked scrolling, draft retention, voice exchange with Element Desktop and local transcription. |
| [0.1.0-29](docs/qa/QA-0.1.0-29.md) | Package and executable renamed to `tmtx`. The new profile leaves the previous one intact. | One-time [manual installation](INSTALL.md). Separate profiles tested, Mint packages launched on virtual X11 and Wayland displays. |
| [0.1.0-28](docs/qa/QA-0.1.0-28.md) | The desktop app is now TMTX. An existing session kept its device ID and private read receipt preference. | Isolated X11 sessions with a local Matrix server and keyring. |
| [0.1.0-27](docs/qa/QA-0.1.0-27.md) | Fixed Cyrillic input with IBus and scrollbar overlap on avatars. 150 tests passed. | Mint 22.3 X11, including binaries from four Debian packages. |
| [0.1.0-26](docs/qa/QA-0.1.0-26.md) | Messages survived disconnection and a saved session restart. Checked private and public receipts and group read status. | Local Synapse and test accounts. |
| [0.1.0-25](docs/qa/QA-0.1.0-25.md) | Exchanged text, Markdown, files, images, audio and video in both directions. Checked notifications and tray behavior. | Debian 10 and 12 on virtual KDE X11 displays. Wayland startup only. |
