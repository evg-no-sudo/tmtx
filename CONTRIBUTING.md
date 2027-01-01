**English** · [Русский](CONTRIBUTING.ru.md)

# Contribute to TMTX

## Report a problem

Check [existing issues](https://github.com/evg-no-sudo/tmtx/issues) and the [roadmap](ROADMAP.md) before [opening an issue](https://github.com/evg-no-sudo/tmtx/issues/new). Include the TMTX version, operating system, package, steps to reproduce, expected result and actual result. On Linux, specify the desktop and X11 or Wayland. On Windows, specify installer or ZIP. For input problems include the keyboard layout and input method. For messaging include the room type and the other client's version.

For account issues, include how many accounts were connected, whether they shared a homeserver, which account was active and where any incorrect badge appeared. For TinyASR, include the spoken language, recognition setting and whether the download or transcription failed. Keep personal recordings private.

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

On Linux, use filters to run the local networking checks separately from tests that require audio fixtures.

```bash
cargo test --manifest-path rust-ui/Cargo.toml --locked --bin tmtx -- --ignored avatars::loopback calls::rtc
```

After building, run `bash rust-ui/tests/ibus-x11.sh release/rust/tmtx` to check Cyrillic input. It requires Xvfb, xauth, D-Bus, IBus with XIM, setxkbmap, xdotool, xclip, libXtst and the ru_RU.UTF-8 locale.

Explain what changed and how you verified it. For UI work, include light and dark screenshots with sample data.

### TinyASR

Use a separate test profile and download TinyASR in the client. Prepare the [speech fixtures](scripts/rust/speech-fixtures.py) in a `clips` directory. Each line of `ru.tsv` contains an Ogg/Opus filename and reference text separated by a tab. Each clip needs a matching `.pcm` file with the same base name (16 kHz, mono, s16le).

```bash
export TMTX_SPEECH_FIXTURES="$PWD/clips"
cargo test --manifest-path rust-ui/Cargo.toml --locked --bin tmtx -- --ignored tinyasr_auto_russian compare_russian_voice
```

The first check uses the first Opus clip for automatic language detection. The second measures word errors across all PCM clips with Russian selected. Adding `--nocapture` prints transcripts. The separate `tinyasr_first_download_and_reuse` test needs network access and a fresh model directory. Keep your everyday profile intact.

## Build packages

[Windows x64 cross-build](docs/windows.md#cross-build-on-linux) · [0.1.0-38 release checks](docs/qa/QA-0.1.0-38.md)

```bash
bash scripts/rust/build-rust.sh
```

The script runs tests and builds the client and installer in the `dev` profile under `release/rust/`. Packaging requires GnuPG, `gdk-pixbuf-thumbnailer` with librsvg, and distribution tools.

| Target | Example | Requirements |
| --- | --- | --- |
| Mint 22.x and 27 | `bash scripts/rust/package-rust-mint.sh 38` | dpkg-deb, desktop-file-validate and a compatible glibc baseline |
| Arch Linux and CachyOS | `bash scripts/rust/package-rust-arch.sh 38` | makepkg, pacman, bsdtar |
| Debian 12 | `bash scripts/rust/package-rust-debian.sh 38 12` | dpkg-deb, desktop-file-validate, matching Debian or `DEBIAN_SYSROOT` |

Prefer building on each target distribution. Use a separate build directory per target. Check glibc and libstdc++ symbol versions with the target loader.

The first argument is the package revision. Use a new number for each release. Debian also takes the major version from 10 to 13 and rebuilds the binaries for it. See [Debian packages](rust-ui/README.md#debian-packages-for-amd64).

Keep `tmtx` identifiers, the `tmtx-v` tag prefix and the Secret Service attributes stable across display name changes. Test upgrades from an earlier package. Update both language versions of the release links, install examples and roadmap. Document which checks ran on target systems, which used APT simulation and which ran binaries on another distribution.

## Publish a release

Publish each regular build as **Latest**. Once the draft’s packages, signatures and checksums are verified, set `tag` to its exact release tag and run the following from the repository root.

```bash
gh release edit "${tag:?Set the release tag}" --draft=false --prerelease=false --latest
gh api repos/evg-no-sudo/tmtx/releases/latest --jq .tag_name
```

Check that the returned tag matches the one you published. Reserve **Pre-release** for experimental builds and leave the current Latest in place. The [TMTX updater](rust-ui/src/updater.rs) can still offer a pre-release with a matching `tmtx-v` tag and signed package. Use a separate tag prefix for experiments outside the regular update channel.

## Translations

The Russian source strings are the GNU gettext message IDs. The other four languages live in [rust-ui/po](rust-ui/po/). Install GNU gettext before building. Cargo runs `msgfmt --check` and embeds the resulting MO files, so the installed client needs no locale packs.

Use `gettext!("…")` for UI text and `gettext_noop!("…")` for labels stored in static tables. Preserve numbered fields such as `{0}` and `{1}`. Never translate message bodies or user-supplied names. Run `python3 rust-ui/po/update.py` after changing labels, then translate new entries in the PO files and check both the sign-in screen and Settings → Language.
