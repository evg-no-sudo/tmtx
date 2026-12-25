"""Remove local workspace names from Rust panic locations without shifting ELF offsets."""
from pathlib import Path
import sys
prefix=bytes(Path.cwd())+b"/"
if len(prefix)>11:
    label=b"/build/"+b"_"*(len(prefix)-11)+b"src/"
    assert len(label)==len(prefix)
    for name in sys.argv[1:]:
        path=Path(name)
        data=path.read_bytes()
        if prefix in data:
            path.write_bytes(data.replace(prefix,label))
