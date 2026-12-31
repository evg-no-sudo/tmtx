**English** · [Русский](QA-0.1.0-38.ru.md)

# TMTX 0.1.0-38

## Accounts

On Linux we updated a signed-in 0.1.0-37 profile and checked that its Matrix device ID stayed the same. We used two isolated Synapse servers with the same username on each. We tested encrypted chats, background delivery, the unread counter, separate drafts, the last selected account after restart, cancelling a third login and signing out of just one account. The original session still worked after restarting.

## Voice messages

We tested the first TinyASR download in a temporary profile, reuse of the cached pack and automatic language selection on Russian and English Opus samples. The app limits recognition to Russian and English and reuses the same multilingual pack. With Russian selected, the Linux CPU run on 16 clips had 8 word edits across 223 reference words (3.59% word error rate). The short English check only confirmed transcription worked.

## Platforms

- Linux passed 193 client and 3 installer tests. The default run skipped seven optional tests. We checked package contents and dependencies, started the six DEB clients on virtual Wayland and X11 displays and compared the Arch client binary with the Mint build. The two-server chat test ran on the Mint 22 build.
- Windows 10 and 11 x64 VMs each passed seven account, profile and language tests plus one offline Russian Opus test with a cached model and the packaged FFmpeg runtime. We did not repeat the live two-server chat test on Windows. The Windows builds have separate GPG signatures and no Authenticode signature.
