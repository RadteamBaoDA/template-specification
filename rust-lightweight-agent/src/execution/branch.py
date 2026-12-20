"""The container is the security boundary. Never execute this on the host."""
import contextlib
import io
import json
from pathlib import Path
import sys

request = json.load(sys.stdin)
root = Path("/tmp")
for name, data in request["files"].items():
    if Path(name).name != name or name in ("", ".", ".."):
        raise ValueError("scratch name")
    (root / name).write_text(data)
with contextlib.redirect_stdout(io.StringIO()) as capture:
    exec(request["code"], {"__name__": "__main__"})
files = {}
for entry in root.iterdir():
    if entry.is_file() and not entry.is_symlink() and entry.stat().st_size <= 8192:
        files[entry.name] = entry.read_text()
        if len(files) > 8:
            raise ValueError("scratch limit")
print(json.dumps({"stdout": capture.getvalue(), "files": files}))
