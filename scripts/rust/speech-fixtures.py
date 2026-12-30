"""Prepare the Russian TMTX comparison from local Google FLEURS test files.

Usage: python3 speech-fixtures.py test.tsv test.tar.gz <new-directory>
Use the Russian ru_ru split. No downloads or access to the user's messages.
"""
import csv
import re
import subprocess
import sys
import tarfile
from pathlib import Path


def select(tsv):
    clips = {}
    seen = set()
    counts = {"MALE": 0, "FEMALE": 0}
    with tsv.open(encoding="utf-8", newline="") as stream:
        for row in csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE):
            uid, name, _, reference, _, samples, gender = row
            if uid in seen or counts[gender] >= 8 or not 80000 <= int(samples) <= 160000:
                continue
            if not re.fullmatch(r"[0-9]+\.wav", name):
                raise ValueError(name)
            clips[name] = reference
            seen.add(uid)
            counts[gender] += 1
            if len(clips) == 16:
                return clips
    raise ValueError("Incomplete Russian test set")


def transcode(wav, target):
    ffmpeg = ["ffmpeg", "-nostdin", "-loglevel", "error", "-n", "-protocol_whitelist", "pipe,file"]
    subprocess.run(ffmpeg + ["-f", "wav", "-i", "pipe:0", "-ac", "1", "-c:a", "libopus",
                             "-b:a", "32k", "-application", "voip", target.with_suffix(".ogg")],
                   input=wav, check=True)
    subprocess.run(ffmpeg + ["-i", target.with_suffix(".ogg"), "-ac", "1", "-ar", "16000",
                             "-f", "s16le", target.with_suffix(".pcm")], check=True)


def prepare(tsv, audio, output):
    clips = select(tsv)
    output.mkdir()
    with tarfile.open(audio, mode="r|gz") as archive:
        for entry in archive:
            name = Path(entry.name).name
            if name in clips and entry.isfile() and entry.size < 2_000_000:
                transcode(archive.extractfile(entry).read(), output / name)
    with (output / "ru.tsv").open("w", encoding="utf-8", newline="\n") as out:
        for name, reference in clips.items():
            clip = (output / name).with_suffix(".pcm")
            if not clip.is_file():
                raise FileNotFoundError(clip)
            print(clip.with_suffix(".ogg").name, reference, sep="\t", file=out)


if __name__ == "__main__":
    prepare(*map(Path, sys.argv[1:]))
