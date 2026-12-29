"""Wrap the existing 256x256 PNG application icon in a Windows ICO resource."""
from pathlib import Path
import struct
import sys

png = (Path(__file__).resolve().parents[2] / "rust-ui/icon.png").read_bytes()
assert struct.unpack(">II", png[16:24]) == (256, 256)
header = struct.pack("<HHHBBBBHHII", 0, 1, 1, 0, 0, 0, 0, 1, 32, len(png), 22)
Path(sys.argv[1]).write_bytes(header + png)
