**English** · [Русский](speech-ru.ru.md)

# Russian voice messages · TinyASR and Whisper

**Historical comparison for [0.1.0-37](QA-0.1.0-37.md).** On this sample, [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) was faster, used less memory and made fewer word errors on all three systems.

[0.1.0-38](QA-0.1.0-38.md) uses only TinyASR on the CPU. The [transcription settings](../../rust-ui/README.md#voice-messages) control the language. A repeat Linux run with Russian selected gave the same 8 edits across 223 words (3.59% WER).

| System | Model | Time, s | Peak MiB | Edits | WER |
| --- | --- | ---: | ---: | ---: | ---: |
| Linux Mint 22.3 | TinyASR | 21.491 | 168.0 | 8 | 3.59% |
| Linux Mint 22.3 | Whisper Base | 303.815 | 349.6 | 49 | 21.97% |
| Linux Mint 22.3 | Whisper Small | 1192.362 | 967.6 | 31 | 13.90% |
| Windows 10 | TinyASR | 21.286 | 139.9 | 8 | 3.59% |
| Windows 10 | Whisper Base | 288.596 | 347.1 | 49 | 21.97% |
| Windows 10 | Whisper Small | 1156.274 | 949.7 | 31 | 13.90% |
| Windows 11 | TinyASR | 22.043 | 109.5 | 8 | 3.59% |
| Windows 11 | Whisper Base | 451.191 | 349.2 | 49 | 21.97% |
| Windows 11 | Whisper Small | 1162.609 | 952.7 | 31 | 13.90% |
| Linux + Vulkan¹ | Whisper Base | 59.805 | 478.9 | 50 | 22.42% |
| Linux + Vulkan¹ | Whisper Small | 183.236 | 1150.9 | 31 | 13.90% |

Time covers all 16 recordings, totaling 127.26 seconds. WER is the number of word insertions, substitutions and deletions divided by 223 reference words. Lower is better. On Linux CPU, TinyASR matched 12 references exactly after normalization, Whisper Small matched 7 and Base matched 3. Small beat TinyASR on one recording. This is a small sample of read speech. Noisy conversation, proper names and punctuation need separate evaluation.

## Method

- We took the first eight male and eight female rows with distinct prompt IDs and durations of 5–10 seconds from the [Google FLEURS Russian test split](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ru_ru). We used no private messages. FFmpeg 6.1.1 encoded mono Opus at 32 kbit/s in voice mode, then decoded it once. Every run used the same 16 kHz signed 16-bit PCM.
- The reference is the normalized sentence in test.tsv. Both transcripts are lowercased, ё becomes е and non-alphanumeric characters separate words. We kept numerals distinct from words.
- We used the TMTX test executable with local model files and Russian selected. Each recording includes loading, integrity checks, unpacking and inference. Download, audio decoding and UI work are excluded. The CPU tests used up to four threads on Xeon E5-2680 v4 processors, the portable Whisper build with AVX disabled and greedy decoding, and TinyASR with beam width 4. The Windows guests had four virtual CPUs each. Some tests ran concurrently. Times are indicative for these builds and machines.
- Linux used eight two-clip processes per model. The table sums clip times and takes the highest process VmHWM. Windows used one process per model and sampled PeakWorkingSet64 every 50 ms. Compare process memory within each OS.
- ¹ The separate Intel Arc A380 run required the Vulkan worker for each clip. Memory is the highest sum of client test and worker RSS sampled every 20 ms. Shared pages may be counted twice. Video memory is excluded. We did not test Windows GPUs.

## Repeat the comparison

The commands below require the [0.1.0-37 source tree](https://github.com/evg-no-sudo/tmtx/tree/tmtx-v0.1.0-37). For the current client, use the [TinyASR checks](../../CONTRIBUTING.md#tinyasr).

Download test.tsv and audio/test.tar.gz from the linked split. Run the [fixture script](../../scripts/rust/speech-fixtures.py) with Python 3 and FFmpeg with libopus. Approve each model download in TMTX and run each model in a separate process. Use a test executable without a sibling GPU worker for the CPU runs.

```sh
python3 scripts/rust/speech-fixtures.py test.tsv test.tar.gz clips
export TMTX_SPEECH_FIXTURES="$PWD/clips"
for model in tinyasr base small; do
  TMTX_BENCH_MODEL="$model" cargo test --locked --manifest-path rust-ui/Cargo.toml --bin tmtx compare_russian_voice -- --ignored --nocapture
done
```

For the Linux batch layout, split ru.tsv into consecutive pairs and keep the PCM files next to each list. For the Vulkan run, put tmtx-speech-gpu next to the test executable and set TMTX_BENCH_BACKEND=vulkan with base or small. A worker failure stops that test.

On Windows, put the x64 test binary and its runtime DLLs in a separate directory and run the following in PowerShell with the same clips and the three cached models.

```powershell
$env:TMTX_SPEECH_FIXTURES = (Resolve-Path .\clips).Path
foreach ($model in 'tinyasr','base','small') {
    $env:TMTX_BENCH_MODEL = $model
    $log = New-TemporaryFile
    $p = Start-Process .\tests.exe -ArgumentList 'compare_russian_voice --ignored --nocapture' -PassThru -NoNewWindow -RedirectStandardOutput $log.FullName
    $peak = 0L
    while (-not $p.HasExited) {
        $p.Refresh()
        $peak = [Math]::Max($peak, $p.PeakWorkingSet64)
        Start-Sleep -Milliseconds 50
    }
    $p.WaitForExit()
    Get-Content $log.FullName
    if (-not (Select-String -Path $log.FullName -Pattern '^test result: ok' -Quiet)) { throw "Test failed for $model" }
    Remove-Item -LiteralPath $log.FullName
    "$model peak MiB $($peak / 1MB)"
}
```
