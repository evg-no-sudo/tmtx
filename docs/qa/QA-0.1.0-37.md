**English** · [Русский](QA-0.1.0-37.ru.md)

# TMTX 0.1.0-37

- The Linux test suite passed 192 client tests and 3 installer tests. Eight optional cases were excluded from that count. We separately approved a first model download in a temporary profile, verified reuse and transcribed an Opus clip with automatic language detection offline.
- On both Windows 10 and 11 x64 VMs, we checked the language menu, model default, supported languages, persistence across restarts and offline Opus recognition. The test image initially lacked vulkan-1.dll. We repeated the checks with the FFmpeg binary and runtime DLLs from the ZIP and all five passed on each version. The tests used cached models on Windows.
- We compared TinyASR and Whisper Base and Small on 16 Russian clips. The [measurements and test procedure](speech-ru.md) include all three systems and an additional Linux Vulkan run.
- We checked package contents and dependencies, launched the six DEB clients on virtual Wayland and X11 displays and compared the Arch client binary to the Mint build. These checks cover startup. They do not cover a full chat session on each distribution or Windows GPU acceleration.
