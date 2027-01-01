**English** · [Русский](QA-0.1.0-39.ru.md)

# TMTX 0.1.0-39

## Chats and public rooms

We ran the Linux client against an isolated Synapse server with two test accounts. The directory listed three public rooms. We searched for a Cyrillic name, inspected the room details and joined an encrypted room. The directory marked it as joined and offered to reopen it. We also checked that joining a room without end-to-end encryption shows an explanation and keeps it out of the chat list. Membership remains on the server.

A test event without a usable room key triggered a tooltip when we hovered over the encryption status. Moving away hid the details without moving the chat header. UI tests covered a history page, a missing backup key, and the arrival of a previously unreadable message. Recovery tests used synthetic inputs. We did not test a user’s personal backup.

## Builds and checks

- Linux passed 197 client and 3 installer tests. The default run skipped seven optional tests.
- Both Mint and all four Debian packages passed APT installation simulations. We started the six packaged clients with the corresponding Ubuntu and Debian libraries on virtual X11 and Wayland displays. These checks did not use full desktop installations. We compared the Arch client binary with the Mint build.
- We cross-compiled the Windows x64 client and tests, checked the runtime files against the pinned hashes, verified the archive contents and checked both GPG signatures. We did not run this build on Windows. The installer has no Authenticode signature.
