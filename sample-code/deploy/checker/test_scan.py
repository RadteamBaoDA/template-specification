import importlib.util
import json
import os
import random
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "scan-corpus"))
import gen_corpus as gc  # noqa: E402

HAVE_DS = importlib.util.find_spec("detect_secrets") is not None
HAVE_ANYDOC = importlib.util.find_spec("anydoc") is not None
needs_ds = unittest.skipUnless(HAVE_DS, "detect-secrets not installed")
needs_anydoc = unittest.skipUnless(HAVE_ANYDOC, "anydoc not installed")


def run_scan(path, extra_env=None):
    env = {k: v for k, v in os.environ.items() if k not in ("FIRECRAWL_API_KEY", "FIRECRAWL_API_URL")}
    env.update(extra_env or {})
    p = subprocess.run([sys.executable, "-I", str(HERE / "scan.py"), str(path)], capture_output=True, text=True, env=env, timeout=300)
    return p.stdout, json.loads(p.stdout)


def write(d, name, text):
    p = Path(d) / name
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(text if isinstance(text, bytes) else text.encode("utf-8"))


def png_bytes():
    raw = b"\x00" + bytes(random.Random(1).randrange(256) for _ in range(3 * 16))
    raw = raw * 16

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def make_docx(paragraphs, image=None):
    body = "".join(f"<w:p><w:r><w:t xml:space=\"preserve\">{p}</w:t></w:r></w:p>" for p in paragraphs)
    ns = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"'
    rels = ""
    if image:
        body += ('<w:p><w:r><w:drawing><wp:inline><wp:extent cx="95250" cy="95250"/><wp:docPr id="1" name="p"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">'
                 '<pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="p"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId9"/></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>')
        rels = '<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>'
    import io
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        z.writestr("_rels/.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/document.xml", f'<?xml version="1.0" encoding="UTF-8"?><w:document {ns}><w:body>{body}</w:body></w:document>')
        z.writestr("word/_rels/document.xml.rels", f'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>')
        if image:
            z.writestr("word/media/image1.png", image)
    return buf.getvalue()


def image_only_pdf():
    img = bytes(range(256)) * 4  # 32x32 gray, no text operators anywhere
    objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>",
        None,
        None,
    ]
    content = b"q 200 0 0 200 0 0 cm /Im0 Do Q"
    out = b"%PDF-1.4\n"
    offs = []
    bodies = [objs[0], objs[1], objs[2],
              b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream",
              b"<< /Type /XObject /Subtype /Image /Width 32 /Height 32 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length %d >>\nstream\n" % len(img) + img + b"\nendstream"]
    for i, b in enumerate(bodies, 1):
        offs.append(len(out))
        out += b"%d 0 obj\n" % i + b + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 6\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % o for o in offs)
    out += b"trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % x
    return out


class PiiRules(unittest.TestCase):
    def test_pii_recall_per_rule_and_lang(self):
        import pii_rules
        for rule in gc.RULES:
            for lang in gc.LANGS:
                ps = gc.positives(rule, lang)
                self.assertEqual(len(ps), 200)
                tp = sum(any(f[0] == rule and f[3] == lang for f in pii_rules.find_pii(t)) for t, _ in ps)
                self.assertGreaterEqual(tp / len(ps), 0.99, f"{rule}/{lang} recall {tp}/{len(ps)}")

    def test_pii_precision_hard_negatives(self):
        import pii_rules
        neg = gc.negatives()
        clean = sum(not pii_rules.find_pii(s) for s in neg)
        self.assertGreaterEqual(clean / len(neg), 0.95, f"clean {clean}/{len(neg)}")

    def test_dedupe_and_same_digit(self):
        import pii_rules
        n = lambda s, t: sum(f[0] == t for f in pii_rules.find_pii(s))  # noqa: E731
        self.assertEqual(n("〒123-4567", "jp_postal"), 1)
        self.assertEqual(n("0000000000000", "credit_card"), 0)
        self.assertEqual(n("CCCD 000000000000", "vn_cccd") + n("CCCD 000000000000", "jp_my_number"), 0)
        self.assertEqual(n("4111 1111 1111 1111", "credit_card"), 1)

    def test_lang_of(self):
        import pii_rules
        self.assertEqual(pii_rules.lang_of("hello"), "en")
        self.assertEqual(pii_rules.lang_of("số điện thoại"), "vi")
        self.assertEqual(pii_rules.lang_of("電話 0312345678"), "ja")
        self.assertEqual(pii_rules.lang_of("カタカナ"), "ja")

    def test_checksums_and_context(self):
        import pii_rules
        types = lambda s: {f[0] for f in pii_rules.find_pii(s)}  # noqa: E731
        self.assertIn("jp_my_number", types("123456789018"))
        self.assertNotIn("jp_my_number", types("123456789019"))
        self.assertIn("vn_cccd", types("CCCD 079123456789"))
        self.assertNotIn("vn_cccd", types("079123456789"))
        self.assertNotIn("vn_cccd", types("CCCD 099123456789"))  # prefix out of range
        self.assertIn("vn_cccd", types("CCCD:\n079123456789"))  # previous line
        self.assertNotIn("vn_cccd", types("CCCD:\n\n079123456789 x\ny\n079123456789"))
        self.assertIn("credit_card", types("4111 1111 1111 1111"))
        self.assertNotIn("credit_card", types("4111 1111 1111 1112"))
        self.assertIn("iban", types("DE89 3704 0044 0532 0130 00"))
        self.assertNotIn("iban", types("DE89 3704 0044 0532 0130 01"))


class Scan(unittest.TestCase):
    @needs_ds
    def test_every_planted_secret_found(self):
        with tempfile.TemporaryDirectory() as d:
            planted = gc.secrets()
            for _, name, text, _ in planted:
                write(d, name, text)
            _, res = run_scan(d)
            st = {f["path"]: f["status"] for f in res["files"]}
            missed = [(lab, name) for lab, name, _, _ in planted if st.get(name) != "secret_blocked"]
            self.assertEqual(missed, [])
            self.assertEqual(res["status"], "secret_blocked")

    @needs_ds
    def test_no_matched_value_in_output(self):
        with tempfile.TemporaryDirectory() as d:
            planted = gc.secrets(n=3)
            for _, name, text, _ in planted:
                write(d, name, text)
            write(d, "pii.txt", "Email jane.doe@example.com and CCCD 079123456789 end")
            out, _ = run_scan(d)
            for _, _, _, v in planted:
                self.assertNotIn(v, out)
            for v in ("jane.doe@example.com", "079123456789", "example.com"):
                self.assertNotIn(v, out)

    @needs_ds
    def test_fixture_statuses(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "secret.txt", "key AKIA" + "IOSFODNN7QRSTUVW" + "\n")
            _, r = run_scan(d)
            self.assertEqual(r["status"], "secret_blocked")
            write(d, "secret.txt", "nothing here\n")
            write(d, "pii.txt", "Contact jane@example.com ID number 079123456789\n")
            _, r = run_scan(d)
            self.assertEqual(r["status"], "pii_warn")
            self.assertTrue(all(isinstance(x, int) for f in r["files"] for fi in f["findings"] for rg in fi["ranges"] for x in rg))
            os.remove(Path(d) / "pii.txt")
            _, r = run_scan(d)
            self.assertEqual(r["status"], "clean")
            self.assertEqual(set(r["versions"]), {"detectSecrets", "anydoc", "rules"})

    def test_hosted_ocr_env_refuses(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "a.txt", "hello\n")
            for var in ("FIRECRAWL_API_KEY", "FIRECRAWL_API_URL"):
                _, r = run_scan(d, {var: "x"})
                self.assertEqual(r["status"], "scan_failed")
                self.assertEqual(r["code"], "HOSTED_OCR_FORBIDDEN")
                self.assertEqual(r["files"], [])

    @needs_anydoc
    def test_scanned_pdf_is_scan_failed(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "scan.pdf", image_only_pdf())
            _, r = run_scan(d)
            self.assertEqual(r["status"], "scan_failed")
            self.assertEqual(r["files"][0]["status"], "scan_failed")

    @needs_anydoc
    @needs_ds
    def test_docx_pii_and_entropy_not_run_on_extracted_docs(self):
        noise = "".join(random.Random(7).choice(gc.B64) for _ in range(400))
        with tempfile.TemporaryDirectory() as d:
            write(d, "img.docx", make_docx(["Quarterly report", noise, "SKU " + noise[:60]], image=png_bytes()))
            _, r = run_scan(d)
            self.assertEqual(r["status"], "clean", r)
        with tempfile.TemporaryDirectory() as d:
            write(d, "pii.docx", make_docx(["Liên hệ: jane@example.com", "CCCD 079123456789"]))
            _, r = run_scan(d)
            self.assertEqual(r["status"], "pii_warn")
            self.assertLessEqual({"email", "vn_cccd"}, {f["type"] for f in r["files"][0]["findings"]})
        with tempfile.TemporaryDirectory() as d:
            write(d, "key.docx", make_docx(["config AKIA" + "IOSFODNN7QRSTUVW"]))
            _, r = run_scan(d)
            self.assertEqual(r["status"], "secret_blocked")

    @needs_anydoc
    @needs_ds
    def test_docx_entropy_gating_non_vacuous(self):
        r = random.Random(3)
        b64 = "".join(r.choice(gc.B64) for _ in range(44))
        with tempfile.TemporaryDirectory() as d:
            write(d, "q.docx", make_docx(["blob = \"%s\"" % b64]))
            write(d, "q.py", f'blob = "{b64}"\n')
            _, r = run_scan(d)
            st = {f["path"]: f["status"] for f in r["files"]}
            self.assertEqual(st["q.py"], "secret_blocked")  # the token is entropy-detectable...
            self.assertNotEqual(st["q.docx"], "secret_blocked")  # ...but not in an extracted document

    def test_unreadable_temp_file_fails_closed(self):
        spec = importlib.util.spec_from_file_location("scan_mod", HERE / "scan.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(OSError):
                mod._secret_findings(Path(d) / "missing.txt", "k = AKIA" + "IOSFODNN7QRSTUVW\n")
            empty = Path(d) / "empty.txt"
            empty.write_text("", encoding="utf-8")
            with self.assertRaises(mod.Failed):
                mod._secret_findings(empty, "k = AKIA" + "IOSFODNN7QRSTUVW\n")

    @needs_ds
    def test_name_based_filters_do_not_skip(self):
        key = "AKIA" + "IOSFODNN7QRSTUVW"
        with tempfile.TemporaryDirectory() as d:
            for name in ("a.svg", "poetry.lock", "package-lock.json", "x.pyc", "y.png.txt"):
                write(d, name, f"k = {key}\n")
            _, r = run_scan(d)
            self.assertEqual({f["path"]: f["status"] for f in r["files"]}, {n: "secret_blocked" for n in ("a.svg", "poetry.lock", "package-lock.json", "x.pyc", "y.png.txt")})

    @needs_ds
    def test_env_and_extensionless_entropy(self):
        r = random.Random(5)
        hx = "".join(r.choice("0123456789abcdef") for _ in range(40))
        with tempfile.TemporaryDirectory() as d:
            for name in (".env", ".env.local", ".npmrc", "Dockerfile", "config"):
                write(d, name, f'BLOB="{hx}"\n')
            _, r = run_scan(d)
            self.assertEqual({f["status"] for f in r["files"]}, {"secret_blocked"}, r)

    @needs_ds
    def test_secret_hard_negative_rates_pinned(self):
        # scan_dir fails closed outside UTF-8 mode, so compute the metrics in a -X utf8 child
        code = "import json,sys;sys.path[:0]=[sys.argv[1],sys.argv[2]];import gen_corpus as g;print(json.dumps(g.secret_metrics()))"
        out = subprocess.run([sys.executable, "-X", "utf8", "-c", code, str(HERE), str(HERE / "scan-corpus")], capture_output=True, text=True, timeout=300, check=True).stdout
        tp, n, fp = json.loads(out)
        self.assertEqual(tp, n)
        self.assertEqual({c: a for c, (a, _) in fp.items() if c in ("uuid", "data_uri", "spreadsheet_id")}, {"uuid": 0, "data_uri": 0, "spreadsheet_id": 0})
        self.assertEqual({c: a == b for c, (a, b) in fp.items() if c in ("sha1", "sha256")}, {"sha1": True, "sha256": True})  # known, accepted: see tuned_on

    @needs_ds
    def test_missing_root_fails_closed(self):
        with tempfile.TemporaryDirectory() as d:
            for target in (Path(d) / "nope", ):
                _, r = run_scan(target)
                self.assertEqual((r["status"], r["code"]), ("scan_failed", "NO_OUTPUT_DIR"))
            write(d, "f.txt", "hi\n")
            _, r = run_scan(Path(d) / "f.txt")
            self.assertEqual((r["status"], r["code"]), ("scan_failed", "NO_OUTPUT_DIR"))

    @needs_ds
    def test_dedupe_anthropic_single_finding(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "a.txt", "k sk-ant-" + "A1b2C3d4E5f6G7h8I9j0K1l2M3\n")
            _, r = run_scan(d)
            self.assertEqual([f["type"] for f in r["files"][0]["findings"]], ["anthropic_api_key"])

    @needs_anydoc
    def test_oversize_document_too_large(self):
        with tempfile.TemporaryDirectory() as d:
            with open(Path(d) / "big.pdf", "wb") as f:
                f.truncate(50 * 1024 * 1024 + 1)
            _, r = run_scan(d)
            self.assertEqual((r["files"][0]["status"], r["files"][0]["code"]), ("scan_failed", "TOO_LARGE"))

    @needs_ds
    def test_secret_and_pii_in_file_name(self):
        key = "AKIA" + "IOSFODNN7QRSTUVW"
        with tempfile.TemporaryDirectory() as d:
            write(d, f"{key}.txt", "hello\n")
            write(d, "jane.doe@example.com.txt", "hello\n")
            write(d, "ok.txt", "hello\n")
            out, r = run_scan(d)
            for v in (key, "jane.doe", "example.com"):
                self.assertNotIn(v, out)
            f = {x["path"]: x for x in r["files"]}
            self.assertEqual(set(f), {"<redacted-name-0>", "<redacted-name-1>", "ok.txt"})
            self.assertEqual(f["<redacted-name-0>"]["status"], "secret_blocked")
            self.assertEqual(f["<redacted-name-1>"]["status"], "pii_warn")
            self.assertEqual(r["status"], "secret_blocked")

    @needs_ds
    def test_entropy_negatives_clean_in_code(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "ok.py", "".join(gc.entropy_negatives()))
            _, r = run_scan(d)
            self.assertEqual(r["status"], "clean", r)

    @needs_ds
    def test_unreadable_binary_is_scan_failed(self):
        with tempfile.TemporaryDirectory() as d:
            write(d, "x.bin", bytes(range(256)))
            _, r = run_scan(d)
            self.assertEqual(r["files"][0]["status"], "scan_failed")

    @needs_ds
    def test_non_ascii_text_with_key_blocked_under_host_locale(self):
        key = "AKIA" + "IOSFODNN7QRSTUVW"
        for name, text in (("jp.txt", "\u65e5\u672c\u8a9e\u306e\u30e1\u30e2 key " + key + "\n"),
                           ("vi.txt", "Kh\u00f3a b\u00ed m\u1eadt \u0111\u00e2y: " + key + "\n"),
                           ("jp.py", "# \u65e5\u672c\u8a9e\nK = '" + key + "'\n")):
            with tempfile.TemporaryDirectory() as d:
                write(d, name, text)
                _, r = run_scan(d)
                self.assertEqual(r["status"], "secret_blocked", name)

    @needs_ds
    def test_forced_non_utf8_env_still_blocked(self):
        key = "AKIA" + "IOSFODNN7QRSTUVW"
        with tempfile.TemporaryDirectory() as d:
            write(d, "jp.txt", "\u65e5\u672c\u8a9e " + key + "\n")
            env = {k: v for k, v in os.environ.items() if k not in ("FIRECRAWL_API_KEY", "FIRECRAWL_API_URL")}
            env.update({"PYTHONUTF8": "0", "LANG": "C", "LC_ALL": "C"})
            env.pop("PYTHONIOENCODING", None)
            p = subprocess.run([sys.executable, str(HERE / "scan.py"), d], capture_output=True, text=True, env=env, timeout=300)
            self.assertEqual(json.loads(p.stdout)["status"], "secret_blocked", p.stdout)


if __name__ == "__main__":
    unittest.main()
