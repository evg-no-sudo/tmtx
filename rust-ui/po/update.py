"""Refresh the GNU gettext template and merge it into the locale catalogs."""
import json
import re
import subprocess
from pathlib import Path

here = Path(__file__).resolve().parent
src = here.parent / "src"
template = here / "tmtx.pot"
# Older xgettext versions have no Rust parser. Extract only marked literals.
literal = re.compile(r'\bgettext(?:_noop)?!\(\s*("(?:[^"\\]|\\.)*")')
entries = {}
for path in sorted(src.rglob("*.rs")):
    if path.name.endswith("tests.rs"):
        continue
    for quoted in literal.findall(path.read_text(encoding="utf-8")):
        entries.setdefault(json.loads(quoted), set()).add(path.relative_to(src).as_posix())

header = template.read_text(encoding="utf-8").split("\n\n", 1)[0]
with template.open("w", encoding="utf-8") as output:
    print(header, file=output)
    for key, sources in entries.items():
        print("\n#:", *sorted(sources), file=output)
        if re.search(r"\{\d+\}", key):
            print("#, python-brace-format", file=output)
        print("msgid", json.dumps(key, ensure_ascii=False), file=output)
        print('msgstr ""', file=output)
for catalog in sorted(here.glob("*.po")):
    subprocess.run(["msgmerge", "--update", "--backup=none", "--no-wrap", "--no-fuzzy-matching",
                    "--no-location", catalog, template], check=True)
