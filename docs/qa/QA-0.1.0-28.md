**English** · [Русский](QA-0.1.0-28.ru.md)

# TMTX 0.1.0-28 · upgrade and profile checks

## Existing profile

A test account signed in with the published Mint 22.x client from 0.1.0-27. We disabled public receipts, closed the process and launched 0.1.0-28 with the same home directory and Secret Service keyring. It resumed without another login. The device ID and private receipt preference remained unchanged. After switching sharing back on, the next public receipt reached the server. A new login registered as **TMTX**. Existing device labels are left alone.

The test used two isolated X11 sessions, a local Synapse server and an encrypted room. It checked the saved session and settings. It did not use a personal account or a production homeserver.

## Packages

- The signed installers extracted from 0.1.0-27 successfully upgraded all seven targets to 0.1.0-28. The tests rejected a modified package, an incorrect version and a replay.
- The tests used isolated APT and pacman environments with simulated installed dependencies. A separate APT simulation checked the dependencies for each of the six DEBs. Full desktop upgrades with Polkit were outside this run.
- Mint-Y resolved the TMTX launcher, icon and window class for all six DEBs on a virtual display. All seven packages contained both user guides.
- 144 client tests, three installer tests and three local network tests passed. The previous Qt build was not rebuilt. Six tests for its power measurement and release selection tools passed.
