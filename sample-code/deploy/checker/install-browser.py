"""Fetch the exact chrome-headless-shell archive Playwright 1.66.1 uses (chromium-headless-shell rev 1260), verify it against a
pinned sha256 and unpack it where Playwright expects it. Fails (non-zero) on any mismatch, so the image build fails.
usage: install-browser.py <url> <sha256> <browsers-dir> <revision>"""
import hashlib, os, sys, urllib.request, zipfile

url, want, root, rev = sys.argv[1:5]
dest = os.path.join(root, f"chromium_headless_shell-{rev}")
tmp = "/tmp/browser.zip"
h = hashlib.sha256()
with urllib.request.urlopen(url, timeout=300) as r, open(tmp, "wb") as f:
    for chunk in iter(lambda: r.read(1 << 20), b""):
        h.update(chunk)
        f.write(chunk)
if h.hexdigest() != want:
    sys.exit(f"browser archive sha256 mismatch: got {h.hexdigest()}, pinned {want}")
os.makedirs(dest, exist_ok=True)
with zipfile.ZipFile(tmp) as z:
    for i in z.infolist():
        p = z.extract(i, dest)
        mode = (i.external_attr >> 16) & 0o777
        if mode:
            os.chmod(p, mode)
open(os.path.join(dest, "INSTALLATION_COMPLETE"), "w").close()
os.remove(tmp)
