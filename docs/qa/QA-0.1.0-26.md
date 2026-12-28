**English** · [Русский](QA-0.1.0-26.ru.md)

# TMTX 0.1.0-26 · receipts and delivery

Two isolated TMTX sessions exchanged four encrypted messages over local Synapse on X11. Server events confirmed public receipts by default, private receipts after disabling sharing, persistence of that preference across a restart and public receipts after enabling sharing again. A missing preference defaults to public. A saved opt-out remains private. Tests covered read errors and damaged preferences.

After sync, two offline messages survived a saved profile restart and arrived once each when connectivity returned. One public reader in a three-member room triggered two checks. Upload cancellation and sending a file, image, audio and video were also checked. Temporary sessions discard the queue on exit. Private readers do not trigger a second check.

Formatting, 143 app tests, three installer tests and three local network tests passed. APT simulated dependency resolution for all six DEBs. The Arch package and both Mint packages contained the same client binary tested on X11. All seven signatures and hashes were verified. The [earlier KDE run](QA-0.1.0-25.md) was not repeated for every platform.
