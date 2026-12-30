# TinyASR

Rust sources, manifest, README and Apache-2.0 license from
[dkaraush/tinyasr at c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84).
Only the native Rust library is built. The repository's models, training tools and web app are excluded.

The client downloads the English/Russian/Ukrainian model, TinyLID and Silero VAD
from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models)
on request. The model card credits [YODAS v3](https://huggingface.co/datasets/espnet/yodas3)
(ESPnet, CC BY 3.0). [Silero VAD](https://github.com/snakers4/silero-vad)
is distributed under the MIT license in SILERO-LICENSE.
