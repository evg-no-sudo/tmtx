**English** · [Русский](QA-0.1.0-40.ru.md)

# TMTX 0.1.0-40

## Window menu on Cinnamon Wayland

A quick right-click on the title bar could dismiss the system menu as soon as the button was released. TMTX now calculates the click position from the visible title bar bounds. It also handles invalid pointer coordinates when the menu is reopened without moving the mouse.

We reproduced the problem on 0.1.0-39. We ran the client from the Mint 27 package in a nested Cinnamon Wayland session on a Mint 22.3 host with a demo profile. All 12 menu openings stayed open after release. We repeated clicks at the same position in normal and maximized windows, dismissed the menu with Escape and an outside click, and used the menu to restore the maximized window.

## Build checks

- 197 client tests, 3 installer tests and 8 window decoration tests passed. The default run skipped 7 optional tests.
- APT simulated installation of all six DEB packages. We launched the packaged clients with the respective Debian 10–13 and Ubuntu 24.04 and 26.04 libraries on X11 and Wayland. We checked the Arch package metadata and compared its executable with the tested Mint binary.
- We cross-compiled the Windows x64 client and tests, checked the runtime file hashes and compared the portable executable with the build output. We did not run this release on Windows.
- We checked the GPG signatures of all nine downloads. The Windows installer signature covers its SHA-256 manifest line. The other signatures cover the files directly.
