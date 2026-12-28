**English** · [Русский](QT.ru.md)

# TMTX on Qt · 1.0.0-11

> On Arch and CachyOS the Qt package also uses the name `tmtx`. Version 0.1.0-29 replaces it. Install only one of these clients. See [switching to the current version](../../INSTALL.md).

This is the previous client. For new installations see [TMTX](../../README.md). The two clients use separate profiles. [Transfer room keys](../../rust-ui/README.md#import-keys-from-qt-or-element-desktop) through an encrypted export.

[Qt release](https://github.com/evg-no-sudo/tmtx/releases/tag/v1.0.0-11) · [Arch installation](ARCH.md) · [KDE notes](KDE.md)

The Qt client is based on [TeleMatrix 1.0.0](https://github.com/gecka/TeleMatrix) and Matrix Rust SDK 0.21.0. It targets KDE Plasma 6 on Arch Linux and CachyOS. It supports direct chats, rooms, spaces, end-to-end encryption and recovery by key or configured passphrase. Use a test account.

## Clipboard attachments

Paste with Ctrl+V or the context menu. Review the files, add a caption or enable image compression. Esc cancels and keeps your draft. Qt accepts up to 64 local files or one clipboard image up to 128 MiB in memory. An uncompressed clipboard image is saved as PNG. For an exact copy including metadata, copy the file and turn compression off.

## Search and selection

Ctrl+Shift+F searches across chats. Ctrl+F searches the current room. Use Enter or the arrow keys to navigate matches. Names filter immediately and message search starts after 400 ms.

In encrypted rooms Qt searches locally using FTS5 with SQLCipher. The index covers decrypted messages, attachment names and captions. It does not download attachment contents for indexing. Disable indexing or clear the index in encrypted room search settings.

**A search involving unencrypted rooms sends the query to the Matrix server**, including a global search covering both kinds of rooms. Use Ctrl+F inside an encrypted room to keep the query local.

Select messages with checkboxes to forward or delete them. The confirmation shows how many you may delete. The client checks permissions again before each request.

## Development and limitations

Testing on Mint covered encrypted rooms with Element, recovery by key, startup under Weston and isolated package updates. Passphrase recovery and spaces were tested with fixtures. Native KWin, Plasma password prompts and KWallet require separate checks. History or delivery state can lag after launch.

See [source](../../src/), [build instructions](ARCH.md), [license](../../LICENSE), [OpenSSL exception](../../src/LEGAL) and [third-party notices](../../src/THIRD_PARTY_NOTICES.md). From the repository root, run `bash scripts/qt/test.sh rust`, `bash scripts/qt/test.sh cpp`, `bash scripts/qt/test-kde.sh` and `bash scripts/qt/test-ui.sh --isolated` after preparing the environment.
