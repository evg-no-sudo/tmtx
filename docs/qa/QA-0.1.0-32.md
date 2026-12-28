**English** · [Русский](QA-0.1.0-32.ru.md)

# TMTX 0.1.0-32 test report

[Download](../../README.md#download) · [Roadmap](../../ROADMAP.md)

## Room mentions

- On an isolated Synapse server, two TMTX clients exchanged encrypted messages in a three-person group. We sent a message with 0.1.0-31, then restarted the sender with the executable from the 0.1.0-32 Mint 27 package. The same profile resumed without another sign-in and kept its Matrix device ID.
- Typing `@харит` showed two matches. Arrow keys changed the selection. Enter inserted the highlighted name without sending a message. The next Enter sent one message. The recipient saw the selected name as a profile link.
- Automated tests covered mouse and keyboard selection, Esc, email addresses, participants who left, multiple mentions, edited drafts, Markdown and replies. The serialized Matrix event included the selected user ID in `m.mentions` and an escaped profile link in the formatted body.
- This run did not test Element Desktop or push notifications.

## Release checks

- Formatting and 172 tests passed, including three local networking tests run separately.
- Verified all seven package checksums and signatures with the release key shipped in 0.1.0-31. Simulated installation and upgrade from 0.1.0-31 with APT for all six DEB packages. Checked the Debian binaries with their target loaders.
- Verified startup and rendering on virtual X11 and Wayland displays with Ubuntu 24.04 and 26.04 libraries for Mint and Debian 10–13 libraries. For Arch and CachyOS, checked package metadata and compared the executable with the tested build. This run did not cover physical GPUs, full desktop sessions or an installed Arch system. Debian 10 and 11 packages are for compatibility testing.
