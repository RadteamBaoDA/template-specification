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
    """-> [(type, start, end, lang)]. `path` is a real file holding `text`."""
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
    return out


def _read(path):
    if path.stat().st_size > MAX_TEXT:
        raise Failed("TEXT_TOO_LARGE")
    data = path.read_bytes()
    if b"\x00" in data[:8192]:
        raise Failed("BINARY_UNSUPPORTED")
    return data.decode("utf-8", errors="replace")


def _extract(path):
    import anydoc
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
    secret = {p: [] for p in texts}
    failed = {}
    with tempfile.TemporaryDirectory() as tmp:
        for entropy in (False, True):
            with transient_settings(_plugins(entropy)):
                for p, text in texts.items():
                    raw_code = p.suffix.lower() in CODE_EXT
                    if raw_code != entropy:
                        continue
                    target, tpath = p, None
                    if p.suffix.lower() in DOC_EXT:
                        tpath = Path(tmp) / f"doc{list(texts).index(p)}.txt"
                        tpath.write_text(text, encoding="utf-8")
                        target = tpath
                    try:
                        secret[p] = _secret_findings(target, text)
                    except Exception:
                        failed[p] = "SECRET_SCAN_FAILED"
                    if tpath:
                        tpath.unlink()
    for p, text in texts.items():
        rel = p.relative_to(root).as_posix()
        if p in failed:
            results[p] = {"path": rel, "status": "scan_failed", "code": failed[p], "findings": []}
            continue
        sec, pii = secret[p], pii_rules.find_pii(text)
        status = "secret_blocked" if sec else "pii_warn" if pii else "clean"
        results[p] = {"path": rel, "status": status, "findings": _group(sec) + _group(pii)}
    out = [results[p] for p in files]
    top = max((f["status"] for f in out), key=RANK.get, default="clean")
    return {"status": top, "files": out, "versions": _versions()}


def main(argv):
    if os.environ.get("FIRECRAWL_API_KEY") or os.environ.get("FIRECRAWL_API_URL"):
        res = {"status": "scan_failed", "code": "HOSTED_OCR_FORBIDDEN", "files": [], "versions": _versions()}
    else:
        try:
            res = scan_dir(Path(argv[1]).resolve())
        except Exception:
            res = {"status": "scan_failed", "code": "SCAN_ERROR", "files": [], "versions": _versions()}
    sys.stdout.write(json.dumps(res, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
