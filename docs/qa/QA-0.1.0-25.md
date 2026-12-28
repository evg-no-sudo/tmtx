**English** · [Русский](QA-0.1.0-25.ru.md)

# TMTX 0.1.0-25 · KDE checks

The Debian 10.13 and 12.15 builds ran in isolated KDE sessions with KWin 5.14.5 and 5.27.5 respectively on virtual X11 displays. Package hashes and extracted contents were checked. The test did not cover graphical installation on physical hardware.

Two temporary TMTX accounts exchanged encrypted messages via local Synapse over HTTPS. Both directions preserved Cyrillic, emoji, newlines, formatting, replies and edits. The server recorded 13 encrypted events, eight uploads and one unencrypted reaction. In-room search worked on Debian 10. PNG previews, WAV audio and WebM video were tested. Playback checks included pausing, seeking and muting via virtual audio output. All eight downloaded copies matched their originals. See the [original hash table](QA-0.1.0-25.ru.md#обмен-через-matrix).

With tray support enabled, closing or pressing Alt+F4 hid the window. Two incoming messages increased the count from zero to one and two. Notifications excluded chat text. Restoring a window could shift it by 29 pixels vertically and up to four horizontally. Typing again after Enter sometimes required refocusing the composer.

KWin 5.14.5 lacked `xdg_wm_base`. Use X11 there. The XWayland workaround was tested with `env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET tmtx-rust-preview`. Native Wayland startup was checked on Debian 12 in demo mode.

Hardware audio, cameras, calls, federation, external links, existing account recovery, KWallet, privileged updates and full KDE exchange on Debian 11 and 13 were outside this run. The suite passed 136 client tests, three installer tests and three local network checks. All seven package signatures and checksums were verified.
