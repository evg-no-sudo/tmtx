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
| [src](src/) and [scripts/qt](scripts/qt/) | Previous Qt client and its build and test tools |

## Run from source

Use current stable Rust and Cargo, a native compiler, Python 3 and binutils on x86_64 Linux. Run commands from the repository root.

```bash
cargo run --manifest-path rust-ui/Cargo.toml --locked -- --demo
```

Demo mode works offline. Replace `--demo` with `--matrix` to connect to a server. Use a separate test environment because the app can open an existing saved profile.

## Test changes

```bash
cargo fmt --manifest-path rust-ui/Cargo.toml -- --check
cargo test --manifest-path rust-ui/Cargo.toml --locked
```

Run local networking tests with `cargo test --manifest-path rust-ui/Cargo.toml --locked -- --ignored`. After building, run `bash rust-ui/tests/ibus-x11.sh release/rust/tmtx-rust-preview` to check Cyrillic input. It requires Xvfb, xauth, D-Bus, IBus with XIM, setxkbmap, xdotool, xclip, libXtst and the ru_RU.UTF-8 locale.

Explain what changed and how you verified it. For UI work, include light and dark screenshots with sample data.

## Build packages

```bash
bash scripts/rust/build-rust.sh
```

The script runs tests and builds the client and installer in the `dev` profile under `release/rust/`. Packaging requires GnuPG, `gdk-pixbuf-thumbnailer` with librsvg, and distribution tools.

| Target | Example | Requirements |
| --- | --- | --- |
| Mint 22.x and 27 | `bash scripts/rust/package-rust-mint.sh 28` | dpkg-deb, desktop-file-validate and a compatible glibc baseline |
| Arch Linux and CachyOS | `bash scripts/rust/package-rust-arch.sh 28` | makepkg, pacman, bsdtar |
| Debian 12 | `bash scripts/rust/package-rust-debian.sh 28 12` | dpkg-deb, desktop-file-validate, matching Debian or `DEBIAN_SYSROOT` |

The first argument is the package revision. Use a new number for each release. Debian also takes the major version from 10 to 13 and rebuilds the binaries for it. See [Debian packages](rust-ui/README.md#debian-packages-for-amd64).

Keep `tmtx-rust-preview` identifiers, the `rust-v` tag prefix and the Secret Service attributes stable across display name changes. Test upgrades from an earlier package. Update both language versions of the release links, install examples and roadmap. Document which checks ran on target systems, which used APT simulation and which ran binaries on another distribution.
