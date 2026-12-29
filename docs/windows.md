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

Open `tmtx.exe` for the sign-in screen or run `tmtx.exe --demo` to try the interface offline. No Matrix account is needed for demo mode. Closing the window exits the app.

The Windows client uses wgpu with DirectX 12, the system locale and native file dialogs. It stores preferences under `%APPDATA%\tmtx` and the local profile under `%LOCALAPPDATA%\TMTX`. The saved session and database key use a per-user Windows Credential Manager entry named `TMTX/Matrix/v1`.

## Test status

On a Windows 11 x64 virtual machine, the first build opened in English, rendered the sign-in screen and demo chat list, maximized, switched between two demo rooms and accepted a text draft. No test messages were sent to a server.

Before a public release, verify sign-in, encrypted chat, credential storage, restart and sign-out with disposable accounts. Test Windows 10 separately. Desktop notifications, tray integration, calling, voice recording, inline playback, transcription, signing and Windows updates still need platform work.
