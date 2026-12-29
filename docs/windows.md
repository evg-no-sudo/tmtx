# TMTX on Windows x64

This branch is an early desktop port based on the 0.1.0-33 Linux release. Use a test account. The executable is unsigned and has no installer or automatic updates.

## Build from Linux

Use the repository root as the working directory. Install Rust 1.96 with the x86_64-pc-windows-gnu standard library, MinGW-w64 GCC and binutils, GNU gettext, and the host C build tools. Ensure that msgfmt and x86_64-w64-mingw32-gcc are on PATH.

```bash
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked --manifest-path rust-ui/Cargo.toml --target x86_64-pc-windows-gnu --bin tmtx
```

With the default Cargo target directory, the executable is in `rust-ui/target/x86_64-pc-windows-gnu/debug/tmtx.exe`. The Linux package installer is a separate binary and is not part of this build.

## Run

Open `tmtx.exe` for the sign-in screen or run `tmtx.exe --demo` to try the interface offline. No Matrix account is needed for demo mode. By default, the close button hides TMTX in the Windows notification area. Click the tray icon to restore the previous chat and draft. Right-click it and select **Quit** to stop TMTX. If Explorer cannot register the icon, the close button exits the app. You can also disable **Close to tray** in **Settings → Notifications**.

The icon shows up to 99 unread notifications, then 99+. Background notifications omit message content. Windows notification settings can suppress them. Audio, voice and video attachments have a download button and show duration when available.

The Windows client uses wgpu with DirectX 12, the system locale and native file dialogs. It stores preferences under `%APPDATA%\tmtx` and the local profile under `%LOCALAPPDATA%\TMTX`. The saved session and database key use a per-user Windows Credential Manager entry named `TMTX/Matrix/v1`.

## Test status

To build the Windows test suite on Linux, run the following command and transfer the generated test executable to a disposable Windows desktop.

```bash
cargo test --locked --manifest-path rust-ui/Cargo.toml --target x86_64-pc-windows-gnu --bin tmtx --no-run
```

Run the test executable with `--test-threads=1`. The session test uses a mock login and logout endpoint on loopback, an isolated Credential Manager entry and a temporary directory with Cyrillic characters. It checks exclusive access, reopens the encrypted SDK database, verifies the same device identity and checks cleanup after logout.

On both Windows 10 and Windows 11 x64 the offline suite passed 158 tests with three ignored. Both systems opened the demo chat, showed the unread badge and removed the tray icon on Quit. On Windows 11 the demo client restored a maximized chat with its draft intact after closing to the tray.

Before publishing, test real sign-in, encrypted chat, notifications, attachment transfers, restart and sign-out against a disposable Matrix server. Calling, voice recording, inline playback, transcription, signing and automatic Windows updates still need platform work.
