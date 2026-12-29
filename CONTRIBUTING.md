**English** · [Русский](CONTRIBUTING.ru.md)

# Contribute to TMTX

## Report a problem

Check [existing issues](https://github.com/evg-no-sudo/tmtx/issues) and the [roadmap](ROADMAP.md) before [opening an issue](https://github.com/evg-no-sudo/tmtx/issues/new). Include the version, package, distribution, desktop, X11 or Wayland, steps to reproduce, expected result and actual result. For input problems include the keyboard layout and input method. For messaging include the room type and the other client's version.

Use a test account. Remove personal data, IDs, server addresses and credentials from logs and screenshots. Never attach tokens, recovery keys, exports or profile data.

## Source layout

| Directory | Contents |
| --- | --- |
| [rust-ui](rust-ui/) | Current client, installer and tests |
| [scripts/rust](scripts/rust/) | Build and package entry points |
| [packaging](packaging/) | Package metadata, icons, signature tooling and integration tests |
| [docs/qa](docs/qa/) | Release test reports |

## Run from source

Use current stable Rust and Cargo, CMake, C and C++ compilers, Python 3, GNU gettext (msgfmt) and binutils on x86_64 Linux. Run commands from the repository root.

```bash
cargo run --manifest-path rust-ui/Cargo.toml --locked -- --demo
```

Demo mode works offline. Replace `--demo` with `--matrix` to connect to a server. Use a separate test environment because the app can open an existing saved profile.

## Test changes

```bash
cargo fmt --manifest-path rust-ui/Cargo.toml -- --check
cargo test --manifest-path rust-ui/Cargo.toml --locked
```

Install FFmpeg or set `TMTX_TEST_FFMPEG` to its executable path. The voice container test skips codec checks when FFmpeg is unavailable.

Run local networking tests with `cargo test --manifest-path rust-ui/Cargo.toml --locked -- --ignored`. After building, run `bash rust-ui/tests/ibus-x11.sh release/rust/tmtx` to check Cyrillic input. It requires Xvfb, xauth, D-Bus, IBus with XIM, setxkbmap, xdotool, xclip, libXtst and the ru_RU.UTF-8 locale.

Explain what changed and how you verified it. For UI work, include light and dark screenshots with sample data.

## Build packages

```bash
bash scripts/rust/build-rust.sh
```

The script runs tests and builds the client and installer in the `dev` profile under `release/rust/`. Packaging requires GnuPG, `gdk-pixbuf-thumbnailer` with librsvg, and distribution tools.

| Target | Example | Requirements |
| --- | --- | --- |
| Mint 22.x and 27 | `bash scripts/rust/package-rust-mint.sh 36` | dpkg-deb, desktop-file-validate and a compatible glibc baseline |
| Arch Linux and CachyOS | `bash scripts/rust/package-rust-arch.sh 36` | makepkg, pacman, bsdtar |
| Debian 12 | `bash scripts/rust/package-rust-debian.sh 36 12` | dpkg-deb, desktop-file-validate, matching Debian or `DEBIAN_SYSROOT` |

Prefer building on each target distribution. When using `DEBIAN_SYSROOT`, configure CMake separately to compile Whisper with compatible C and C++ headers. Use a separate build directory per target. Check glibc and libstdc++ symbol versions with the target loader.

The first argument is the package revision. Use a new number for each release. Debian also takes the major version from 10 to 13 and rebuilds the binaries for it. See [Debian packages](rust-ui/README.md#debian-packages-for-amd64).

Keep `tmtx` identifiers, the `tmtx-v` tag prefix and the Secret Service attributes stable across display name changes. Test upgrades from an earlier package. Update both language versions of the release links, install examples and roadmap. Document which checks ran on target systems, which used APT simulation and which ran binaries on another distribution.


## Translations

The Russian source strings are the GNU gettext message IDs. The other four languages live in [rust-ui/po](rust-ui/po/). Install GNU gettext before building. Cargo runs `msgfmt --check` and embeds the resulting MO files, so the installed client needs no locale packs.

Use `gettext!("…")` for UI text and `gettext_noop!("…")` for labels stored in static tables. Preserve numbered fields such as `{0}` and `{1}`. Never translate message bodies or user-supplied names. Run `python3 rust-ui/po/update.py` after changing labels, then translate new entries in the PO files and check both the sign-in screen and Settings → Language.

## Local speech acceleration

On Linux the package scripts build a separate Vulkan worker when the Vulkan development headers, loader library, CMake, GCC and `glslc` are available. They use the whisper.cpp source from the locked whisper-rs-sys dependency. The Windows cross-build also uses the MinGW-w64 tools and the verified Vulkan DLL in the runtime package. For an unpackaged build, run `bash scripts/rust/build-speech-gpu.sh linux release/rust` next to the standard build step.

- Set `TMTX_VULKAN=on` when packaging to require the worker, or `off` for CPU only. The default is `auto`.
- For `DEBIAN_SYSROOT` builds, set `TMTX_SPEECH_WORKER` to an absolute path to the worker built against the target libraries. Without it, automatic packaging keeps CPU support only.
- Put the worker in `/usr/lib/tmtx` for a Linux package or beside the executable for Windows and local builds. Run `tmtx-speech-gpu --probe` to check hardware detection.
- The worker receives verified model bytes and decoded samples through a pipe. A failure or timeout triggers CPU processing and a five-minute pause before retrying acceleration. No additional model download is needed.
