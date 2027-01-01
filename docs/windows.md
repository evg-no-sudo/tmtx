**English** · [Русский](windows.ru.md)

# TMTX on Windows x64

TMTX 0.1.0-40 is a test build for Windows 10 and 11 x64. Use test accounts. The app and installer do not have Authenticode signatures.

[Download](../README.md#download) · [Release files and signatures](https://github.com/evg-no-sudo/tmtx/releases/tag/tmtx-v0.1.0-40) · [User guide](../rust-ui/README.md) · [Test report](qa/QA-0.1.0-40.md)

| Choose | Installation | Updates |
| --- | --- | --- |
| Installer (.exe) | Current user, Start menu shortcut | Settings → Updates |
| ZIP | Extract the whole folder and launch `tmtx.exe` | Download and extract the new archive manually |

Both editions store saved sessions under the Windows user profile. Copying the ZIP folder to a second computer does not transfer your accounts.

## Before installation

Download the matching `.sig` alongside the package. The ZIP signature covers the archive. The installer signature covers one line of [SHA256SUMS-0.1.0-40](https://github.com/evg-no-sudo/tmtx/releases/download/tmtx-v0.1.0-40/SHA256SUMS-0.1.0-40) containing the installer hash and filename. To verify it, calculate the line from the downloaded installer with its original filename. Use lowercase SHA-256, two spaces, the filename and a single LF.

The [Linux instructions](../INSTALL.md#2-verify-the-signature) identify the project key and fingerprint. With the verified key saved as `tmtx.asc` in a fresh directory, use the relevant command in Bash with GNU coreutils and GnuPG. Stop if verification fails.

```bash
gpg --batch --dearmor -o tmtx.gpg tmtx.asc
base=tmtx-0.1.0-40-windows-x64
# Installer
sha256sum "$base.exe" | gpgv --keyring ./tmtx.gpg "$base.exe.sig" -
# ZIP
gpgv --keyring ./tmtx.gpg "$base.zip.sig" "$base.zip"
```

## Install and run

Click the avatar above Settings and select **Add account** to connect another homeserver. Each session has its own credentials. The [account switcher](../rust-ui/README.md#multiple-accounts) shows unread counts per account. The tray icon counts notifications across accounts.

The setup program installs for the current user under `%LOCALAPPDATA%\Programs\TMTX\<version>` and adds a Start menu shortcut. For the ZIP edition, extract the entire folder and run `tmtx.exe`. Run `tmtx.exe --demo` for an offline preview.

- During sign-in, choose **Cancel** or press **Esc** to return to the sign-in form. TMTX keeps the server and username for another attempt and clears the password. Cancelling a saved session leaves it available to resume. After eight seconds the screen shows the elapsed time. Password sign-in allows up to five minutes for server-directed retries.
- The close button hides the app in the notification area by default. Click the tray icon to restore the chat or use **Quit** in its context menu. If Explorer cannot register the icon, the close button exits. Change this in **Settings → Notifications**.
- The tray icon counts unread notifications up to 99+. Background notifications omit message content. Windows notification settings can suppress them.
- Use the microphone next to the empty composer to record a voice message. Enable microphone access for desktop apps in Windows. The app uses WinMM and bundled FFmpeg to produce Ogg/Opus.
- The player uses bundled libmpv. Transcription runs locally. TinyASR runs on the CPU. Choose Russian, English or **Detect automatically** in **Settings → Language → Speech recognition**. All accounts share the 37.4 MiB TinyASR download under `%LOCALAPPDATA%\TMTX\models`. Calls use the default browser.
- Preferences are in `%APPDATA%\tmtx`. Profiles are under `%LOCALAPPDATA%\TMTX`. The original profile keeps its Windows Credential Manager entry `TMTX/Matrix/v1`. Each additional account uses a separate directory and a separate credential entry with the same opaque profile ID. The uninstaller preserves saved sessions. To remove a session, switch to that account and sign out.

## Cross-build on Linux

Use Rust 1.96 with the x86_64-pc-windows-gnu standard library, MinGW-w64 POSIX GCC/G++, windres, libclang, CMake, GNU gettext, Python 3, NSIS, GnuPG and zip. Use an absolute Cargo target directory.

```bash
export CARGO_PROFILE_DEV_DEBUG=0
bash scripts/rust/build-windows.sh
bash scripts/rust/package-windows.sh 0.1.0-40 /path/to/runtime
```

With older MinGW headers missing the thread power throttling definitions, set the following compatibility flags before building.

```bash
export CMAKE_C_FLAGS="-DTHREAD_POWER_THROTTLING_STATE=PROCESS_POWER_THROTTLING_STATE -DTHREAD_POWER_THROTTLING_CURRENT_VERSION=1 -DTHREAD_POWER_THROTTLING_EXECUTION_SPEED=1"
```

The runtime directory must contain the seven files in [runtime.sha256](../packaging/windows/runtime.sha256). The test build uses the x86_64 FFmpeg and mpv-dev archives from [mpv-winbuild-cmake 20261210](https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210), Ubuntu's gpgv-win32 2.4.4, GCC 13 POSIX MinGW-w64 runtime libraries and MSYS2 Vulkan Loader 1.4.370.0. Review the pinned versions and corresponding source and license distribution before public release.

## Updates

The installed edition looks for a newer `tmtx-v<version>` release containing `tmtx-<version>-windows-x64.exe` and its `.sig` file. The portable ZIP has no automatic installation path. The signing script `scripts/rust/sign-windows.sh <version>` signs the single LF-terminated sha256sum line with the project release key. This binds the installer to its platform and version. The bundled gpgv checks this detached signature before setup starts. The user can defer restart. Each installation keeps previous version directories, whose uninstallers remove only their own files.

## Verification

Run the test executable alongside the bundled runtime files with `--test-threads=1`. The saved-session test uses a mock server, isolated Credential Manager entries and a temporary directory with Cyrillic characters. It checks exclusive access, device identity after reopening the encrypted database, and whether logging out leaves the other profile intact.

Set `TMTX_TEST_SLOW_LOGIN=1` to exercise a 150-second server delay instead of one second in `login_respects_server_retry_and_reports_rejection`. The loopback server requests a delay, then rejects the dummy credentials. The test checks that the SDK waited and the client reported the rejection.

Select individual tests by name with `<test-name> --ignored --test-threads=1` on a disposable desktop with an audio input and output. Set `TMTX_MATRIX_FIXTURES` to a private fixture directory and use a temporary LOCALAPPDATA with verified TinyASR files for offline recognition. The [first-download test](../CONTRIBUTING.md#tinyasr) requires a separate empty model directory and network access. For the offline speech test set `TMTX_SPEECH_FIXTURES` to a directory with a Russian Opus clip and a ru.tsv file containing the filename and reference text separated by a tab. Fixtures include a Russian sample.ogg, video.mp4, image.png, report.txt, a CA certificate, a client certificate and key, and qa.json with server, password and room for two test accounts named alpha and beta. The server requires client TLS and both users must belong to the same encrypted room. The signature test uses a separate sign folder containing gpgv.exe, a test release.gpg and test.sig for the manifest of a file named tmtx-0.1.0-34-windows-x64.exe containing the seven bytes `fixture`. Keep all test credentials and models out of the installation package.

### Test build 0.1.0-40

We cross-compiled the Windows x64 app and tests and verified package contents and signatures. We did not run this build on Windows.

### Test build 0.1.0-38

On Windows 10 and 11 x64 VMs, seven account, profile and language checks passed per system, along with an offline Russian Opus test using the packaged FFmpeg runtime. The [two-server messaging test](qa/QA-0.1.0-38.md) ran on Linux. We still need to repeat it on Windows. The following sections describe earlier interoperability tests.

### Test build 0.1.0-33

On Windows 10 and 11 x64 the client was installed on per-user test desktops. Two TMTX sessions exchanged a Markdown message with a link, a reply and five attachments through an isolated Synapse server. The receiving client checked the decrypted bytes for a document, image, audio, video and voice message. The Windows 11 client retried a rate-limited login and completed the test. The first Windows 10 run identified a missing Vulkan loader required by FFmpeg and libmpv. Both packages now carry the DLL beside the application.

The tests cover virtual audio input, Ogg/Opus encoding, playback, nonempty decoded video frames, local speech recognition, avatar updates, a local MatrixRTC widget handshake and rejection of altered packages or versions. See the [Element call tests](#element-call-tests) for live interoperability results. Physical audio devices, microphone quality and an end-to-end upgrade from a published Windows release still need verification.

### Element call tests

The Windows port was tested in two encrypted direct chats against Element Desktop 1.12.38 on Linux. Each Windows VM ran an instrumented TMTX build with an ephemeral Matrix account. A local Synapse server and LiveKit backed the calls. The test used the Element Call widget from the desktop distribution, a local test token service and browser-generated audio and video. We checked WebRTC traffic and increasing decoded video frame counts at both endpoints. Classic used a direct network path. TURN traversal, public MatrixRTC services and group calls remain untested.

| Client | Classic to Element | Classic from Element | MatrixRTC to Element | MatrixRTC from Element |
| --- | --- | --- | --- | --- |
| Windows 10 x64, Chrome for Testing 159 | Passed | Passed | Passed with clock correction | Passed with clock correction |
| Windows 11 x64, Edge | Passed | Passed | Passed with clock correction | Passed with clock correction |

Both guest clocks were about 11 hours ahead of the server. With that skew, MatrixRTC exchanged packets but decoded no video. The successful MatrixRTC runs used a clock correction confined to the test widget. The distributed client does not modify clocks. Check time synchronization if video stays blank. The original Edge on the Windows 10 test image timed out during widget startup. Chrome also needed a second attempt after a slow first launch from the virtual DVD.

During each drop we disconnected the Windows VM's virtual network adapter and then restored its link. The initial Windows 10 failure coincided with the server running a delayed leave before the next refresh. TMTX now extends this device's scheduled empty membership event to 45 seconds. If the server refuses the longer delay with HTTP 400, TMTX retries the widget's original request once. An explicit hangup still ends the call immediately.

| Call | Windows 10 | Windows 11 |
| --- | --- | --- |
| Classic, incoming | Media resumed after about 10 s offline | Media resumed after about 10 s offline |
| MatrixRTC, initial build | Incoming call recovered after about 6 s offline. An outgoing call ended after about 11 s offline. | Incoming call recovered after about 11 s offline |
| MatrixRTC, extended delay | Outgoing call recovered after about 15 s offline | Outgoing call recovered after about 15 s offline |

On both systems the remote video briefly stalled after reconnection, then decoded frame counts continued increasing at both endpoints without redialling. The message sent during the outage arrived exactly once in each test. Explicit hangup completed within about a second. A separate Windows 11 call succeeded when the test gateway rejected 45 seconds and the client fell back to the original 18 seconds. Hosts with stricter limits may still drop calls during a prolonged outage.

Closing the window left the tray icon available in the overflow area on both desktops. Clicking the icon restored the window. Opening the chat reset the badge to zero. On Windows 10 the server reported seven notifications, including four encrypted Classic signalling events. On Windows 11 it reported four, including one MatrixRTC ring. Both tray badges showed the three actual messages. Call alerts remained available. The filter only discounts recognised signals in the available timeline. Unavailable history and events that cannot yet be decrypted may still contribute to the server count.

Both systems displayed a new-message notification with TMTX hidden and restored the window when the notification was clicked. The chat still requires manual selection. Incoming call alerts use separate wording. Windows accepted the call notification on both systems and the Windows 11 call banner was also verified visually. TMTX now uses the server's event age when available to avoid suppressing fresh messages if the local clock is ahead.
