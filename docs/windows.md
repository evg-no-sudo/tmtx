# TMTX on Windows x64

This test build shares the Linux 0.1.0-33 client, UI and Matrix SDK. The installer and app do not have Authenticode signatures. Use a disposable account for testing.

## Install and run

The setup program installs for the current user under `%LOCALAPPDATA%\Programs\TMTX\<version>` and adds a Start menu shortcut. For the ZIP edition, extract the entire folder and run `tmtx.exe`. Run `tmtx.exe --demo` for an offline preview.

- The close button hides the app in the notification area by default. Click the tray icon to restore the chat or use **Quit** in its context menu. If Explorer cannot register the icon, the close button exits. Change this in **Settings → Notifications**.
- The tray icon counts unread notifications up to 99+. Background notifications omit message content. Windows notification settings can suppress them.
- Use the microphone next to the empty composer to record a voice message. Enable microphone access for desktop apps in Windows. The app uses WinMM and bundled FFmpeg to produce Ogg/Opus.
- The player uses bundled libmpv. Transcription runs locally. The first request downloads the selected Whisper model under `%LOCALAPPDATA%\TMTX\models`. Calls use the default browser.
- Preferences are in `%APPDATA%\tmtx`, the local profile in `%LOCALAPPDATA%\TMTX`, and the session and database key in Windows Credential Manager under `TMTX/Matrix/v1`. The uninstaller preserves the profile. Sign out first to remove the saved session.

## Cross-build on Linux

Use Rust 1.96 with the x86_64-pc-windows-gnu standard library, MinGW-w64 POSIX GCC/G++, windres, libclang, CMake, GNU gettext, Python 3, NSIS, GnuPG and zip. Use an absolute Cargo target directory. The script runs Cargo outside the Linux configuration to regenerate whisper.cpp bindings for the Windows ABI.

```bash
export CARGO_PROFILE_DEV_DEBUG=0
bash scripts/rust/build-windows.sh
bash scripts/rust/package-windows.sh 0.1.0-33 /path/to/runtime
```

With older MinGW headers missing the thread power throttling definitions, set the following compatibility flags before building.

```bash
export CMAKE_C_FLAGS="-DTHREAD_POWER_THROTTLING_STATE=PROCESS_POWER_THROTTLING_STATE -DTHREAD_POWER_THROTTLING_CURRENT_VERSION=1 -DTHREAD_POWER_THROTTLING_EXECUTION_SPEED=1"
```

The runtime directory must contain the seven files in [runtime.sha256](../packaging/windows/runtime.sha256). The test build uses the x86_64 FFmpeg and mpv-dev archives from [mpv-winbuild-cmake 20261210](https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210), Ubuntu's gpgv-win32 2.4.4, GCC 13 POSIX MinGW-w64 runtime libraries and MSYS2 Vulkan Loader 1.4.370.0. Review the pinned versions and corresponding source and license distribution before public release.

## Updates

The installed edition looks for a newer `tmtx-v<version>` release containing `tmtx-<version>-windows-x64.exe` and its `.sig` file. The portable ZIP has no automatic installation path. The signing script `scripts/rust/sign-windows.sh <version>` signs the single LF-terminated sha256sum line with the project release key. This binds the installer to its platform and version. The bundled gpgv checks this detached signature before setup starts. The user can defer restart. Each installation keeps previous version directories, whose uninstallers remove only their own files.

## Verification

Run the test executable alongside the bundled runtime files with `--test-threads=1`. The saved-session test uses a mock server, an isolated Credential Manager entry and a temporary directory with Cyrillic characters. It checks exclusive access, device identity after reopening the encrypted database, and logout cleanup.

Run the remaining tests separately with `--ignored --test-threads=1` on a disposable desktop with an audio input and output. Set `TMTX_MATRIX_FIXTURES` to a private fixture directory and use a temporary LOCALAPPDATA with a verified Base model. Fixtures include a Russian sample.ogg, video.mp4, image.png, report.txt, a CA certificate, a client certificate and key, and qa.json with server, password and room for two test accounts named alpha and beta. The server requires client TLS and both users must belong to the same encrypted room. The signature test uses a separate sign folder containing gpgv.exe, a test release.gpg and test.sig for the manifest of a file named tmtx-0.1.0-34-windows-x64.exe containing the seven bytes `fixture`. Keep all test credentials and models out of the installation package.

### Test build 0.1.0-33

On Windows 10 and 11 x64 the client was installed on per-user test desktops. Two TMTX sessions exchanged a Markdown message with a link, a reply and five attachments through an isolated Synapse server. The receiving client checked the decrypted bytes for a document, image, audio, video and voice message. The Windows 11 client retried a rate-limited login and completed the test. The first Windows 10 run identified a missing Vulkan loader required by FFmpeg and libmpv. Both packages now carry the DLL beside the application.

The tests cover virtual audio input, Ogg/Opus encoding, playback, nonempty decoded video frames, local speech recognition, avatar updates, a local MatrixRTC widget handshake and rejection of altered packages or versions. Live calls with Element, physical audio devices, microphone quality and an end-to-end upgrade from a published Windows release still need verification.
