"""Runs only inside a disposable, disconnected container."""
import io
import re
import subprocess
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET

fmt, action, page = sys.argv[1:]
data = sys.stdin.buffer.read(8388609)
if len(data) > 8388608:
    raise ValueError("input limit")
source = Path("source." + fmt)
source.write_bytes(data)
if fmt != "pdf":
    with zipfile.ZipFile(io.BytesIO(data)) as book:
        if len(book.infolist()) > 1024 or sum(x.file_size for x in book.infolist()) > 33554432:
            raise ValueError("archive limit")
        for item in book.infolist():
            name = item.filename.lower()
            if any(k in name for k in ("vba", "external", "activex", "embeddings", "connections", "querytable", "macrosheet", "oleobject", "scripts/")):
                raise ValueError("active content")
            if name.endswith((".rels", ".xml")):
                raw = book.read(item)
                if b"<!DOCTYPE" in raw or b"\x00" in raw:
                    raise ValueError("unsupported XML")
                for node in ET.fromstring(raw).iter():
                    if node.get("TargetMode", "").lower() == "external":
                        raise ValueError("external link")
                    if node.tag.split("}")[-1] == "f" and re.search(r"\[|://|\\|\||WEBSERVICE|DDE|HYPERLINK|RTD|INDIRECT|CALL\s*\(", node.text or "", re.I):
                        raise ValueError("unsafe formula")
    if action == "calculate":
        # Force a fresh evaluation even if the source requested manual mode.
        with zipfile.ZipFile(io.BytesIO(data)) as book, zipfile.ZipFile(source, "w", zipfile.ZIP_DEFLATED) as out:
            for item in book.infolist():
                raw = book.read(item)
                if item.filename.startswith("xl/worksheets/") and item.filename.endswith(".xml"):
                    root = ET.fromstring(raw)
                    for cell in root.iterfind(".//{*}c"):
                        if cell.find("{*}f") is not None:
                            for cache in cell.findall("{*}v"):
                                cell.remove(cache)
                    raw = ET.tostring(root, encoding="utf-8")
                if item.filename == "xl/workbook.xml":
                    raw = raw.replace(b'calcMode="manual"', b'calcMode="auto"')
                out.writestr(item.filename, raw)
    target = "xlsx" if action == "calculate" else "pdf"
    Path("out").mkdir()
    subprocess.run(["soffice", "-env:UserInstallation=file:///tmp/profile", "--headless", "--norestore", "--convert-to", target, "--outdir", "out", source], stdout=subprocess.DEVNULL, check=True)
    source = Path("out/source." + target)
if action == "calculate":
    sys.stdout.buffer.write(source.read_bytes())
else:
    info = subprocess.check_output(["pdfinfo", source])
    count = int(re.search(rb"(?m)^Pages:\s+(\d+)", info)[1])
    if not 1 <= int(page) <= count <= 256:
        raise ValueError("page limit")
    subprocess.run(["pdftoppm", "-singlefile", "-f", page, "-l", page, "-scale-to", "1600", "-png", source, "render"], check=True)
    sys.stdout.buffer.write(count.to_bytes(4, "big") + Path("render.png").read_bytes())
