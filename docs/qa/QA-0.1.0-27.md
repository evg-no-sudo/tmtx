**English** · [Русский](QA-0.1.0-27.ru.md)

# TMTX 0.1.0-27 · input and scrolling

On Mint 22.3 under Xvfb with IBus, the keyboard test produced `привет 123 abc` instead of the earlier `п 123 abc`. The test used physical keycodes and switched keyboard layouts. Run `bash rust-ui/tests/ibus-x11.sh /path/to/tmtx-rust-preview` to repeat it. Checks covered case, repeated characters, ё, selection replacement, editing and search. All four Debian binaries passed the input test on the Mint host. Native Debian and Wayland UI tests were outside this run.

For 30 and 500 messages the expanded scrollbar stayed clear of avatars and hovering did not move messages. Dragging, both themes and widths of 720 and 1360 pixels were checked during development.

All 150 tests passed. Six DEBs passed metadata, integrity and simulated APT checks. The Arch and Mint client binaries matched. Seven signed packages and SHA-256 checksums were published.
