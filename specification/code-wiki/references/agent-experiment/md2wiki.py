"""Pack a folder of wiki .md pages into the wiki.json shape check_citations.py reads.
Usage: md2wiki.py <wiki dir> <out.json>
"""
import json
import sys
from pathlib import Path

src, out = Path(sys.argv[1]), Path(sys.argv[2])
pages = {p.stem: {"id": p.stem, "content": p.read_text(encoding="utf-8")}
         for p in sorted(src.glob("*.md"))}
assert pages, f"no .md pages in {src}"
out.write_text(json.dumps({"generated_pages": pages}, ensure_ascii=False), encoding="utf-8")
print(f"{len(pages)} pages -> {out}")
