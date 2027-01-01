**English** · [Русский](README.ru.md)

# TMTX user guide

TMTX runs on Linux (X11 and Wayland) and [Windows 10 and 11 x64](https://github.com/evg-no-sudo/tmtx/blob/main/docs/windows.md). Linux is in public beta. Windows builds are for testing. Run `tmtx --demo` for an offline preview.

[Installation](https://github.com/evg-no-sudo/tmtx/blob/main/INSTALL.md) · [Accounts](#multiple-accounts) · [Voice](#voice-messages) · [Messages](#messages-and-formatting) · [Search](#local-search) · [Files](#attachments-and-playback) · [Recovery](#verify-a-device-and-restore-keys) · [Updates](#updates)

## Language

TMTX follows the system language and falls back to English. Choose a language on the sign-in screen or under **Settings → Language**. Choose **System** to follow the desktop again. The selection is saved separately from your Matrix account.

## Sign in

Launch **TMTX** from your desktop or run `tmtx`. Enter the full HTTPS origin of your homeserver, without a path, your username and your password. Check the address before entering your password. Redirects are disabled.

TMTX saves sessions by default. For a temporary session, open **Advanced options** and select **Temporary session**. Each session and its database key are stored separately in Secret Service via `secret-tool` on Linux or Credential Manager on Windows. TMTX does not store your password. On Linux the first database stays in `~/.local/share/tmtx/store`. Additional profiles use separate `account-*/store` directories. Only one process can open a given profile at a time.

For KWallet 6, enable Secret Service and the QCA OpenSSL plugin. If the keyring is locked, unlock it and choose **Resume saved session**. Logging out removes the saved local keys after the server confirms logout. **Do not log out to update the app.**

After sync, choose a chat. The app starts with the logo in the conversation area. Restoring from the tray keeps your selected chat.

## Multiple accounts

Click the avatar above Settings or open **Settings → Account → Accounts**. Choose **Add account**, enter the homeserver address and sign in. Verify each new session separately. To return without signing in, select **Accounts** on the sign-in screen.

**Switching.** If the names match, check the homeserver in the full Matrix ID below each name. Click the account you want. Each account keeps its own open conversation, drafts and outgoing queue. Switching stops media playback. Finish or cancel a voice recording before switching.

**Notifications.** Connected accounts keep receiving messages in the background. In this [example](https://github.com/evg-no-sudo/tmtx/blob/main/docs/accounts.png), the personal account is open and the work account has one unread notification.

| Where to look | What the badge counts |
| --- | --- |
| Avatar above Settings | Notifications on your other accounts |
| Row in the account switcher | Notifications on that account |
| TMTX tray icon | Notifications across all accounts |

An **!** replaces the number when an account needs attention. Open that account to check for a sign-in issue, a device verification request or an incoming call.

**Restarting and signing out.** On restart, TMTX reconnects saved sessions and selects the last active saved account. Temporary sessions require another sign-in. Save important drafts separately before restarting. To sign out of one account, switch to it and sign out in Settings. Other accounts stay connected.

## Chats and spaces

Press **Ctrl+N** or click the pencil to search by name or Matrix ID. Confirm to open an existing encrypted conversation or invite someone to a new one. Choose **Create room** to set the room name, members, description, address and history access. Rooms are encrypted, invite-only by default and closed to guests. You can restrict membership to your server. Directory listing is a separate choice for open rooms.

Select **Public rooms** in **Rooms** or the **Ctrl+N** window to search your current homeserver by name, address or topic. Select a room for details or to copy its link. Joining requires confirmation. If you join a room without end-to-end encryption, use another Matrix client to read it.

If some messages are unavailable, hover over the encryption status under the chat title to see how many events still need keys and check recovery progress.

The sidebar lists encrypted rooms you have joined. Pick a space above search to include rooms in its nested spaces. Choose **All spaces** and **All** to search all available chats. Right-click a chat to pin it, change notifications, mark it read, search or copy its name. Stars reflect the server's `m.favourite` tag.

## Messages and formatting

Type `@` and part of a name or Matrix ID to mention someone in the room. Click a suggestion or use ↑ and ↓, then Enter to select. Press Enter again to send. Esc closes the list. Only selected names are highlighted and sent as Matrix mentions.

**Enter** sends. **Shift+Enter** adds a line. Pasting preserves line breaks. Drafts are separate for each room. Select text and right-click **Formatting**, use a shortcut or type markup directly.

| Style | Markup | Shortcut |
| --- | --- | --- |
| Bold | `**important**` | Ctrl+B |
| Italic | `__text__` or `*text*` | Ctrl+I |
| Underline | `++text++` | Ctrl+U |
| Strikethrough | `~~text~~` | Ctrl+Shift+S |
| Inline code | `` `x = 1` `` | Ctrl+Shift+M |
| Code block | Three backticks before and after the block | Ctrl+Shift+D |
| Quote | `> Quote` | Ctrl+Shift+Q |
| Spoiler | `\|\|ending\|\|` | Ctrl+Shift+P |
| Link | `[Matrix](https://matrix.org/)` | Ctrl+K |

Escape literal markup with a backslash. TMTX sends both plain text and formatted HTML. A spoiler is a visual cover only. Click to reveal or hide it. The plain fallback replaces it with **[Spoiler]**. Incoming plain text is displayed as sent. Hover over HTTP or HTTPS links to inspect them and Ctrl-click to open the browser.

Right-click a message to reply, edit your text, forward or select several messages. Click a quote to jump to the original when available. Forwarding adds the original author's Matrix ID by default. This is sender-supplied attribution. You can omit it. Confirm the destination room before forwarding. Files are encrypted again. Deleting a selection requires permission for all items. The server checks each one, so some deletions may fail. Pinning exposes event IDs to the server.

## Delivery and read receipts

After the first sync you can continue composing during a network outage. Text and replies immediately appear in the timeline. The Matrix SDK retries in order within each chat. A saved session retains the queue across restarts. **Closing a temporary session discards unsent messages.** Retry or remove failed items. Attachments enter the queue after confirmation and you can cancel an active upload.

| Mark | Meaning |
| --- | --- |
| Clock | Waiting for the server |
| ✓ | Accepted by the server |
| ✓✓ | At least one other participant sent a public receipt for this or a later loaded message in the main timeline |

Private and thread-only receipts do not count. To send automatic receipts privately, turn off **Settings → Notifications → Share read receipts**. Public receipts are on by default if you have no saved preference. **Read receipts and reactions** lists visible receipts and reactions.

Click the timestamp to react. Seven frequent reactions appear first. Choose the same one again to remove it. Frequency counts are local. **Reactions are sent in the clear**, even in encrypted rooms. The server can see the author, emoji and target event ID.

## Local search

Use **Ctrl+F** for the current room and **Ctrl+Shift+F** for the selected chats. Search is case-insensitive and returns up to 100 matches, including attachment names. Click a result or choose **Show in history** to fetch its context. This sends the event ID to the server. Your query stays local.

The index covers downloaded, decrypted history. Sync, edits, deletions and newly received keys update it. A deleted message may remain visible until the deletion arrives. Background indexing fetches up to 100 events per page at least two seconds apart without downloading attachments or marking rooms read. Temporary sessions limit each pass to ten pages across all rooms.

Saved profiles keep encrypted records and keyed search tokens in `store/search-v1.sqlite`. Record sizes, edit times, database structure and repeated tokens can still be observed. Temporary sessions use memory. Turn off **Index history in the background** to stop background work. **Clear search index** clears indexed content and progress but retains deletion markers. Loading messages again can index them again.

## Chat history

Scroll up for earlier messages. After five pages without visible messages, click **Load earlier messages** to continue. The main timeline normally keeps up to 500 messages. Use **History** for older pages, **Earlier** and **Later** to navigate and **Back to chat** to return. New messages continue to arrive.

Choose **Full history** to load all available pages for one room. Pause stops after the current request. Resume retries a failed or repeated page token. Use **Top** to jump to the beginning. After scrolling up, click the down arrow above the composer to return to the latest message. The number above the arrow counts incoming messages that arrive while you browse older ones, even in muted rooms. Returning to the bottom clears the count. The arrow also exits the archive view and keeps your draft. This removes the 500-message limit for that room until the end of the session. Large chats can use substantial memory. The app lays out visible rows and a small margin. Server access limits and missing keys still apply.

## Voice messages

With the message field empty, hold the microphone to record and release to send. Slide left to discard or up to lock recording. You can also click once to record hands-free. Stop to preview, then send or delete. Escape cancels the recording. The maximum length is 15 minutes. TMTX sends Ogg/Opus audio with Matrix voice metadata. On Linux, recording requires `parec` from PulseAudio utilities and `opus-tools`. Transcription uses the system `ffmpeg`. Windows packages include FFmpeg and require microphone access for desktop apps to record. Local transcription accepts voice messages up to 15 minutes long in Ogg, WebM, M4A, AAC, MP3, FLAC and WAV formats.

Click the small waveform and **A** next to the download arrow to transcribe a voice message. Click again to collapse the text. Transcription stays local. TinyASR uses the CPU. TMTX keeps up to 32 transcripts in memory and never posts them to the chat. The audio must be available to the client. Check important details against the recording.

In **Settings → Language → Speech recognition**, select Russian or English, or choose **Detect automatically** to pick one of those two languages per recording. The initial setting is **Interface language** for Russian and English interfaces and automatic detection for other interfaces. Previously selected unsupported languages also fall back to automatic detection.

Starting with 0.1.0-38, TinyASR is the only engine. All accounts under the same OS user share one 37.4 MiB download. TMTX reuses an existing TinyASR pack and leaves old model files on disk.

On first use, approve the download from Hugging Face. TMTX checks each file against its SHA-256 digest and reuses it after restart. Models are stored in `$XDG_DATA_HOME/tmtx/models`, normally `~/.local/share/tmtx/models`, or `%LOCALAPPDATA%\TMTX\models` on Windows.

## Attachments and playback

Click the paperclip and choose **Photo or video** for PNG, JPEG, MP4, M4V, WebM or MOV, or **File** for any file, including audio. On Linux the system file picker uses Zenity, included as a package dependency. You can also drag files into the window.

Opening the menu leaves the clipboard untouched. Choose **Paste from clipboard** or press **Ctrl+V** or **Shift+Insert** in the message field to paste. The clipboard accepts `image/png` and `text/uri-list`. On Wayland this depends on compositor support or XWayland. On GNOME without XWayland, install `wl-clipboard` for images and files.

Review the room, file list and previews before confirming. **Esc** cancels. Select up to eight nonempty regular files totalling 24 MiB. Server limits may be lower. Directories and symlinks are rejected. PNG and JPEG images can contain up to 24 million pixels and measure up to 16,384 pixels per side. Photos retain metadata, including possible location information. Screenshots are encoded as PNG. Files are separate encrypted events. Draft text and replies stay in the composer. After a partial failure, check which files remain before retrying.

In the attachment preview, press **Enter** to send the files or **Esc** to cancel. Your draft stays in the composer.

TMTX checks file extensions and headers for audio and video. Recognized media use `m.audio` or `m.video`. Other files use `m.file`. Click play or the video to download it fully and play inline. Click again to pause, drag the slider to seek, use the speaker to mute and the down arrow to save. Switching chats, hiding the window in the tray or starting another recording stops playback.

Debian 10 and 11 use system `libmpv.so.1`. Other Linux builds use `libmpv.so.2`. Mint and Debian 12–13 packages depend on `libmpv2`, Arch and CachyOS on `mpv`. On Linux, decrypted data reaches the player through an anonymous in-memory file descriptor. Windows packages include libmpv. If a codec is unavailable, save the original for an external player.

PNG and JPEG previews up to 8 MiB with known sizes can load automatically. Click the thumbnail or eye icon to open the viewer. Use the arrow keys to browse, scroll or double-click to zoom, drag to pan, **0** to reset, **F11** for full screen, **Ctrl+C** to copy, **Ctrl+S** to save and **Esc** to close. Manual downloads support up to 24 MiB. Choose a new full path. Saved files are unencrypted. The saved profile's encrypted media cache targets 128 MiB after cleanup. The SQLite file may be larger. Temporary sessions use memory.

## Notifications and tray

Background notifications show **New message** without names, room titles or message content. Notification rules determine the tray count, capped visually at 99+. Reading the end of an active chat updates it after server confirmation. Background sync and browsing older history do not clear it. Marking a chat read from the list uses a private receipt.

Closing the window normally hides it in the tray when available. To change this, toggle **Settings → Notifications → Close to tray**. On Linux the tray requires StatusNotifierItem. GNOME may need AppIndicator. Without a tray, closing exits. Choose **Quit** to quit. Hiding keeps sync running. Lock the desktop to protect the open session.

## Appearance and avatars

Open settings from the login screen or the bottom of the sidebar. Six palettes support light and dark modes and five saturation levels. Toggle the gradient and pattern separately. On Linux, display preferences live in `$XDG_CONFIG_HOME/tmtx/appearance`, usually under `~/.config`. They survive logout.

Room photos take priority over profile photos. TMTX can fetch originals up to 2 MiB if thumbnails fail. PNG, JPEG, GIF and WebP are supported with one frame for animations. Missing photos use initials or the room icon. Hover over a group member's name to see their Matrix ID.

Saved sessions preload avatars from the media cache using an encrypted list of up to 128 entries. Matrix sync delivers changes. Visible fallback profiles are checked every 15 minutes. A temporary error keeps the previous photo and retries after a minute.

## Verify a device and restore keys

After signing in, use a trusted session or choose **Restore** to enter a recovery key or previously configured passphrase. Preserve all spaces. To verify, choose **Verify device** and open another trusted session for the same account. Accept only requests you initiated. Compare all seven emoji in order on both screens. Confirm on both only if they match. Otherwise reject. Verification times out after five minutes. QR codes and verifying other users are not supported.

When reopening a saved session, TMTX requests missing keys for affected rooms. Loading recent messages in quiet rooms is part of normal sync.

A backup key may arrive after verification. Once available, TMTX processes the open room first, then pinned rooms and the rest. Incoming keys trigger decryption retries. If gaps remain, check the same dates on a trusted device and allow its backup to finish. Try **History** again. **Do not reset the backup to fix missing messages.** Verification cannot restore keys absent from the backup and all your devices.

## Import keys from Element Desktop

1. On a device that can read the history, export room keys from encryption settings. In Element Desktop look under advanced settings.
2. Choose a separate passphrase. Transfer the encrypted file to your device and store the passphrase separately.
3. Sign into the same account with a saved session. Open **Settings → Account → Import keys**. Select the file, drop it on the import window or enter its full path. Enter the exact file passphrase.
4. Wait for the import count and check older messages before removing any previous profile. Reimporting the same file may yield zero new keys.

To export, choose **Export keys** in account settings. Use a new filename and confirm a separate passphrase of at least 12 characters. TMTX supports encrypted Megolm v1 files up to 128 MiB. Only import trusted exports for your account. The file contains session keys. Message history must still be available from Matrix. The SDK may back up imported keys. Device verification is separate.

## Calls

Calls are experimental. Click the phone icon and choose a method. Keep TMTX running while using the browser tab. Linux requires `xdg-open` and a WebRTC browser. One call can be active at a time.

- **MatrixRTC** uses the Element Call widget for direct and group calls. The default is `https://call.element.io/room/`. The widget receives room, participant, device and call data. Choose a trusted widget. Set `TMTX_ELEMENT_CALL_URL` to an HTTPS URL without a query or fragment to use your own. See [server setup](https://github.com/element-hq/element-call/blob/main/docs/self_hosting.md).
- **Element Classic** supports encrypted one-to-one chats using [Matrix VoIP](https://spec.matrix.org/latest/client-server-api/#voice-over-ip). Direct connections may reveal your IP address to the other person. TMTX requests TURN from the homeserver. Without TURN some networks may prevent a connection. Group calls, transfers and adding video mid-call are unsupported in this mode.

The local page at `127.0.0.1` must connect within 45 seconds. Do not share its one-time address. Refreshing will not resume the call. The Matrix password and access token stay out of the browser. End the call from the tab or the phone button in TMTX.

## Updates

On Windows the installer edition supports in-app updates. For the ZIP edition, download and extract the new archive manually. The instructions below cover Linux packages.

TMTX checks GitHub releases once at startup outside demo mode. For a manual check, open **Settings → Updates → Check for updates**. The updater matches `tmtx-v` releases to your package target and verifies the signature before requesting authorization and before installation. During download, the progress bar shows the percentage and data transferred. Once installation succeeds, choose **Restart** or **Later**. If you defer, you can restart from **Settings → Updates**. Save drafts before restarting. A temporary session requires another sign-in.

Starting with 0.1.0-29 the package is `tmtx`. Install it manually once when switching from an earlier version. It starts with a new profile and does not migrate old sessions. Have a trusted device or recovery key available and review your privacy settings after signing in. When moving between Debian releases, manually install the matching DEB. APT can fetch required dependencies from configured repositories.

## Debian packages for amd64

For Debian 13, choose `tmtx_0.1.0-40-debian13_amd64.deb`. Build with `bash scripts/rust/package-rust-debian.sh 40 13` on the target release or set `DEBIAN_SYSROOT` for cross-version linking. See [build instructions](https://github.com/evg-no-sudo/tmtx/blob/main/CONTRIBUTING.md). Packages for Debian 10 and 11 are for compatibility testing. Use a maintained system for regular messaging.

## Third-party components

The emoji picker includes seven categories and 3,736 Unicode options. Sheets `emoji/1.png` through `emoji/8.png` come from [Telegram Desktop resources](https://github.com/telegramdesktop/tdesktop/tree/bd702c452113f5bca52843154c809dc882ba0b81/Telegram/Resources/emoji). Cells were reduced from 72 to 36 pixels. Update the images together with `table.txt` and `sections.txt` from the codegen_emoji table for lib_ui 632ae6ac4e1750900bbb2f40241b2e60eea00cef.

Verification and reaction images use Noto Color Emoji (Google, SIL Open Font License 1.1). The modified egui-winit 0.32.3 in `vendor/egui-winit` uses Apache-2.0. Changes in `src/lib.rs` cover binary clipboard data, the Cinnamon window identifier and IBus commits without preedit.

Wayland window decorations use a [modified sctk-adwaita 0.10.1](vendor/sctk-adwaita/ORIGIN.md) (MIT) with the Cantarell fallback font (SIL Open Font License 1.1).

Open Sans Regular and SemiBold — digitized data copyright © 2010–2011 Google Corporation. Licensed under the Apache License 2.0 (see vendor/egui-winit/LICENSE-APACHE).
