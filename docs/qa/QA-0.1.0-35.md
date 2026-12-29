**English** · [Русский](QA-0.1.0-35.ru.md)

# TMTX 0.1.0-35

The Linux run passed all 190 client tests and 3 installer tests.

- Image previews retained the position of a visible message in 35- and 500-message histories. The cases included missing dimensions, a portrait image with landscape metadata, and removal from the preview cache.
- The reaction details test covered skin tone modifiers, a heart, a composite emoji and a text key. Participant names stayed aligned with read receipts.
- The Linux Vulkan workers transcribed a Russian test recording using the Base model on Intel Arc A380. The client also completed transcription with software-only Vulkan and with the driver unavailable, using the CPU. The Debian 10 package runs on the CPU only.
- Windows x64 checks covered cross-compiling the client and tests, bundling the worker and verifying the release signatures. This run did not test Windows GPU hardware or repeat the earlier [Windows 10 and 11 virtual machine checks](../windows.md#verification).
