"""Trusted bootstrap for a single disposable worker. User scripts run only here."""
import base64
import importlib.metadata
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def dependencies(req):
    from packaging.requirements import Requirement
    missing = []
    for line in req["python"].splitlines():
        line = line.partition("#")[0].strip()
        if not line:
            continue
        try:
            package = Requirement(line)
            if package.marker and not package.marker.evaluate():
                continue
            version = importlib.metadata.version(package.name)
            if package.url or package.extras or version not in package.specifier:
                missing.append(line)
        except (ValueError, importlib.metadata.PackageNotFoundError):
            missing.append(line)
    if req["node"]:
        check = """
const fs=require('fs'), semver=require('/opt/office/node_modules/semver');
const missing=[];
for(const [name,range] of Object.entries(JSON.parse(fs.readFileSync(0,'utf8')))){
  try {
    if(!/^(?:@[a-z0-9_-]+\/)?[a-z0-9_-][a-z0-9_.-]*$/i.test(name))throw Error();
    const v=require('/opt/office/node_modules/'+name+'/package.json').version;
    if(!semver.satisfies(v,range))throw Error();
  } catch {missing.push(name)}
}
console.log(JSON.stringify(missing));
"""
        missing.extend(json.loads(subprocess.check_output(
            ["node", "-e", check], input=json.dumps(req["node"]).encode(), timeout=4)))
    return {"missing": missing, "ready": not missing,
            "executables": {n: bool(shutil.which(n)) for n in
                            ("python3", "node", "soffice", "pdftoppm", "tesseract")}}


def validate(fmt, data):
    import io
    import zipfile
    from xml.etree import ElementTree as ET
    if fmt == "pdf":
        subprocess.run(["pdfinfo", "-"], input=data, check=True, stdout=subprocess.DEVNULL)
    else:
        root, tag = {"docx": ("word/document.xml", "document"),
                     "pptx": ("ppt/presentation.xml", "presentation"),
                     "xlsx": ("xl/workbook.xml", "workbook")}[fmt]
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            if len(z.infolist()) > 1024 or sum(e.file_size for e in z.infolist()) > 33554432:
                raise ValueError("archive limit")
            if len(set(z.namelist())) != len(z.namelist()) or z.testzip():
                raise ValueError("invalid archive")
            for name in z.namelist():
                if z.getinfo(name).is_dir() and z.getinfo(name).file_size == 0:
                    continue
                if any(k in name.lower() for k in ("vbaproject", "activex", "externallinks", "embeddings/")):
                    raise ValueError("active content")
                if name.endswith((".xml", ".rels")):
                    raw = z.read(name)
                    if b"<!DOCTYPE" in raw or b"\x00" in raw:
                        raise ValueError("unsupported XML")
                    ET.fromstring(raw)
            if not ET.fromstring(z.read(root)).tag.endswith("}" + tag):
                raise ValueError("invalid root")
            z.getinfo("[Content_Types].xml")
            z.getinfo("_rels/.rels")
        if fmt == "docx":
            from docx import Document
            doc = Document(io.BytesIO(data))
            if not (doc.paragraphs or doc.tables or doc.inline_shapes):
                raise ValueError("empty document")
        if fmt == "xlsx":
            import openpyxl
            if not openpyxl.load_workbook(io.BytesIO(data), read_only=True).sheetnames:
                raise ValueError("missing worksheet")
        if fmt == "pptx":
            from pptx import Presentation
            if not Presentation(io.BytesIO(data)).slides:
                raise ValueError("missing slide")
    print(json.dumps({"valid": True, "format": fmt}))


def execute(job):
    if not dependencies(job["requirements"])["ready"]:
        raise ValueError("missing dependencies")
    for name, data in job["files"].items():
        path = Path(name)
        path.parent.mkdir(exist_ok=True, parents=True)
        with path.open("xb") as f:
            f.write(base64.b64decode(data, validate=True))
    Path("node_modules").symlink_to("/opt/office/node_modules")
    script = job["script"]
    os.environ.update(SKILL_DIR=str(Path.cwd()), CLAUDE_SKILL_DIR=str(Path.cwd()))
    command = ["python3", "-E", "-s"] if script.endswith(".py") else ["node"]
    output = Path(job["output"])
    if output.exists():
        raise ValueError("output collision")
    subprocess.run([*command, script, *(job["args"] or [])], check=True, timeout=18,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if output.is_symlink() or not output.is_file() or output.stat().st_size > 8388608:
        raise ValueError("invalid output")
    sys.stdout.buffer.write(output.read_bytes())


action = sys.argv[1]
if action == "probe":
    print(json.dumps(dependencies(json.load(sys.stdin))))
elif action == "run":
    execute(json.load(sys.stdin))
else:
    validate(action, sys.stdin.buffer.read())
