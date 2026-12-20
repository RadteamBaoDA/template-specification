"""Output secret/PII scan. Usage: python3 scan.py <dir>. Prints one ScanResult JSON object on stdout.

Matched values are never printed or logged: only type enums, counts, offsets and language tags.
Local only: refuses to start when a hosted-OCR credential is present, never passes ocr="hosted".
Exit code is 0 whenever a ScanResult was printed.
"""
import json
import os
import re
import sys
import tempfile
from collections import OrderedDict
from importlib import metadata
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pii_rules  # noqa: E402

MAX_TEXT = 50 * 1024 * 1024
DOC_EXT = {".docx", ".xlsx", ".pptx", ".odt", ".ods", ".odp", ".rtf", ".epub", ".csv", ".pdf"}
# High-entropy plugins run on raw code and config only: prose, IDs and product codes in documents are noise.
CODE_EXT = {".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".json", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".conf", ".env",
            ".properties", ".sh", ".bash", ".rs", ".go", ".java", ".rb", ".php", ".cs", ".c", ".cpp", ".h", ".xml", ".tf"}
PATTERN_PLUGINS = ["AWSKeyDetector", "PrivateKeyDetector", "JwtTokenDetector", "GitHubTokenDetector", "SlackDetector", "StripeDetector",
                   "BasicAuthDetector", "AzureStorageKeyDetector", "KeywordDetector"]
CUSTOM_PLUGINS = ["OpenAIKey", "AnthropicKey", "GoogleApiKey"]
RANK = {"secret_blocked": 3, "scan_failed": 2, "pii_warn": 1, "clean": 0}


def _version(pkg):
    try:
        return metadata.version(pkg)
    except Exception:
        return "unknown"


def _versions():
    return {"detectSecrets": _version("detect-secrets"), "anydoc": _version("firecrawl-anydoc"), "rules": pii_rules.RULES_VERSION}


class Failed(Exception):
    def __init__(self, code):
        self.code = code


def _slug(secret_type):
    return re.sub(r"[^a-z0-9]+", "_", secret_type.lower()).strip("_")


def _plugins(entropy):
    cfg = json.loads((HERE / ".secrets.baseline-config.json").read_text())
    custom_path = "file://" + (HERE / "secrets_plugins.py").as_posix()
    plugins = [{"name": n} for n in PATTERN_PLUGINS] + [{"name": n, "path": custom_path} for n in CUSTOM_PLUGINS]
    if entropy:
        plugins += [{"name": "Base64HighEntropyString", "limit": cfg["base64_limit"]}, {"name": "HexHighEntropyString", "limit": cfg["hex_limit"]}]
    return {"plugins_used": plugins}


def _secret_findings(path, text):
    """-> [(type, start, end, lang)]. `path` is a temp file under a neutral name holding `text`, so detect-secrets'
    name-based filters (svg, lock files, ...) never skip it."""
    # detect-secrets swallows read/decode errors inside scan_file and reports no findings; prove the file is readable
    # first, so an unscanned file can never come back clean.
    with open(path, encoding="utf-8") as fh:
        if text.strip() and not fh.read().strip():
            raise Failed("SECRET_SCAN_FAILED")
    from detect_secrets import SecretsCollection
    sc = SecretsCollection()
    sc.scan_file(str(path))
    lines = text.split("\n")
    starts = [0]
    for ln in lines:
        starts.append(starts[-1] + len(ln) + 1)
    out = []
    for _, found in sc.data.items():
        for s in found:
            i = (s.line_number or 1) - 1
            line = lines[i] if 0 <= i < len(lines) else ""
            k = line.find(s.secret_value) if s.secret_value else -1
            a = starts[i] + (k if k >= 0 else 0)
            b = a + (len(s.secret_value) if k >= 0 else len(line))
            out.append((_slug(s.type), a, b, pii_rules.lang_of(line)))
    return pii_rules.dedupe(out)


def _is_code(p):
    """Raw code/config (entropy plugins run): known suffix, dotfile configs (.env*, .npmrc, ...) and extensionless files."""
    sfx = p.suffix.lower()
    return sfx in CODE_EXT or (sfx not in DOC_EXT and (sfx == "" or p.name.startswith(".")))


def _read(path):
    if path.stat().st_size > MAX_TEXT:
        raise Failed("TEXT_TOO_LARGE")
    data = path.read_bytes()
    if b"\x00" in data[:8192]:
        raise Failed("BINARY_UNSUPPORTED")
    return data.decode("utf-8", errors="replace")


def _extract(path):
    import anydoc
    if path.stat().st_size > MAX_TEXT:
        raise Failed("TOO_LARGE")
    try:
        text = anydoc.to_markdown(path)  # local mode only, never ocr="hosted"
    except anydoc.NeedsOcrError:
        raise Failed("NEEDS_OCR")
    except Exception:
        raise Failed("EXTRACT_FAILED")
    if len(text.encode("utf-8")) > MAX_TEXT:
        raise Failed("TEXT_TOO_LARGE")
    return text


def _group(findings):
    g = OrderedDict()
    for t, a, b, lang in findings:
        e = g.setdefault((t, lang), {"type": t, "count": 0, "ranges": [], "lang": lang})
        e["count"] += 1
        e["ranges"].append([a, b])
    return list(g.values())


def scan_dir(root):
    from detect_secrets.settings import transient_settings
    files = [p for p in sorted(root.rglob("*")) if p.is_file()]
    texts, results = {}, {}
    for p in files:
        rel = p.relative_to(root).as_posix()
        try:
            texts[p] = _extract(p) if p.suffix.lower() in DOC_EXT else _read(p)
        except Failed as e:
            results[p] = {"path": rel, "status": "scan_failed", "code": e.code, "findings": []}
        except Exception:
            results[p] = {"path": rel, "status": "scan_failed", "code": "READ_FAILED", "findings": []}
    rels = {p: p.relative_to(root).as_posix() for p in files}
    secret = {p: [] for p in texts}
    name_sec = {}
    failed = {}
    with tempfile.TemporaryDirectory() as tmp:
        def scan_text(i, text, suffix='.txt'):
            if not sys.flags.utf8_mode:  # fail closed: detect-secrets would skip non-locale text silently
                raise Failed("DECODE_FAILED")
            t = Path(tmp) / f"t{i}{suffix}"
            t.write_text(text, encoding="utf-8")
            try:
                return _secret_findings(t, text)
            finally:
                t.unlink()
        for entropy in (False, True):
            with transient_settings(_plugins(entropy)):
                for i, p in enumerate(files):
                    if not entropy:  # file names are never code: pattern plugins only
                        try:
                            name_sec[p] = scan_text(f"n{i}", rels[p])
                        except Exception:
                            name_sec[p] = [("name_scan_failed", 0, len(rels[p]), "en")]
                    if p not in texts or _is_code(p) != entropy:
                        continue
                    try:
                        secret[p] = scan_text(i, texts[p], p.suffix.lower() if p.suffix.lower() in CODE_EXT else '.txt')
                    except Exception:
                        failed[p] = "SECRET_SCAN_FAILED"
    redacted = 0
    for p in files:
        rel = rels[p]
        nsec, npii = name_sec[p], pii_rules.find_pii(rel)
        base = results.get(p)
        if p in failed:
            base = {"status": "scan_failed", "code": failed[p], "findings": []}
        elif p in texts:
            sec, pii = secret[p], pii_rules.find_pii(texts[p])
            base = {"status": "secret_blocked" if sec else "pii_warn" if pii else "clean", "findings": _group(sec) + _group(pii)}
        else:
            base = {k: v for k, v in base.items() if k != "path"}
        if nsec or npii:  # never echo a name that holds a secret or PII
            rel = f"<redacted-name-{redacted}>"
            redacted += 1
            base["findings"] = base["findings"] + _group(nsec) + _group(npii)
            if nsec:
                base["status"] = "secret_blocked"
                base.pop("code", None)
            elif RANK["pii_warn"] > RANK[base["status"]]:
                base["status"] = "pii_warn"
        results[p] = {"path": rel, **base}
    out = [results[p] for p in files]
    top = max((f["status"] for f in out), key=RANK.get, default="clean")
    return {"status": top, "files": out, "versions": _versions()}


def _ensure_utf8():
    """detect-secrets opens files in the locale encoding and silently skips undecodable ones (false clean).
    Re-run under -X utf8 (subprocess, not execv: execv does not replace the process on Windows)."""
    if sys.flags.utf8_mode:
        return
    import subprocess
    cmd = [sys.executable, "-X", "utf8"] + (["-I"] if sys.flags.isolated else []) + [str(Path(__file__).resolve())] + sys.argv[1:]
    sys.exit(subprocess.call(cmd))


def main(argv):
    if os.environ.get("FIRECRAWL_API_KEY") or os.environ.get("FIRECRAWL_API_URL"):
        res = {"status": "scan_failed", "code": "HOSTED_OCR_FORBIDDEN", "files": [], "versions": _versions()}
    else:
        try:
            root = Path(argv[1]).resolve()
            if not root.is_dir():
                raise Failed("NO_OUTPUT_DIR")
            res = scan_dir(root)
        except Failed as e:
            res = {"status": "scan_failed", "code": e.code, "files": [], "versions": _versions()}
        except Exception:
            res = {"status": "scan_failed", "code": "SCAN_ERROR", "files": [], "versions": _versions()}
    sys.stdout.write(json.dumps(res, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    _ensure_utf8()
    sys.exit(main(sys.argv))
