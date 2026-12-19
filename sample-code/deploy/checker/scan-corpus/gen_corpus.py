"""Deterministic corpus for the output scan. Everything is synthetic; nothing is real.

`python gen_corpus.py --report` prints measured precision and recall per rule and language.
"""
import random
import string
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

SEED = 20261219
N = 200
RULES = ["email", "url", "credit_card", "iban", "vn_cccd", "vn_phone", "jp_phone", "jp_my_number", "jp_postal"]
LANGS = ["en", "vi", "ja"]

# --- value generators ------------------------------------------------------


def _digits(r, n):
    return "".join(r.choice("0123456789") for _ in range(n))


def luhn_card(r):
    body = r.choice("45") + _digits(r, 14)
    total = 0
    for i, ch in enumerate(reversed(body)):
        d = int(ch)
        if i % 2 == 0:
            d *= 2
            d -= 9 if d > 9 else 0
        total += d
    return body + str((10 - total % 10) % 10)


def bad_luhn(r):
    while True:
        v = r.choice("45") + _digits(r, 15)
        if not _luhn_ok(v):
            return v


def _luhn_ok(v):
    t = 0
    for i, ch in enumerate(reversed(v)):
        d = int(ch)
        if i % 2 == 1:
            d *= 2
            d -= 9 if d > 9 else 0
        t += d
    return t % 10 == 0


def iban(r, valid=True):
    cc = r.choice(["DE", "GB", "FR"])
    if cc == "DE":
        bban = _digits(r, 18)
    elif cc == "GB":
        bban = "".join(r.choice(string.ascii_uppercase) for _ in range(4)) + _digits(r, 14)
    else:
        bban = _digits(r, 10) + "".join(r.choice(string.ascii_uppercase + string.digits) for _ in range(11)) + _digits(r, 2)
    num = "".join(str(int(c, 36)) for c in bban + cc) + "00"
    chk = 98 - int(num) % 97
    if not valid:
        chk = (chk + r.randint(1, 50)) % 97 or 5
        chk = max(chk, 3)
    s = f"{cc}{chk:02d}{bban}"
    return s if r.random() < 0.5 else " ".join(s[i:i + 4] for i in range(0, len(s), 4))


def my_number(r, valid=True):
    d = [r.randint(0, 9) for _ in range(11)]
    w = [6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2]
    rem = sum(a * b for a, b in zip(d, w)) % 11
    chk = 0 if rem <= 1 else 11 - rem
    if not valid:
        chk = (chk + r.randint(1, 9)) % 10
    return "".join(map(str, d)) + str(chk)


def cccd(r):
    return f"{r.randint(1, 96):03d}{r.randint(0, 3)}{_digits(r, 8)}"


def vn_phone(r):
    base = r.choice("35789") + _digits(r, 8)
    return r.choice([f"0{base}", f"0{base[:3]} {base[3:6]} {base[6:]}", f"0{base[:3]}.{base[3:6]}.{base[6:]}", f"+84{base}", f"+84 {base[:2]} {base[2:6]} {base[6:]}"])


def jp_phone(r):
    return r.choice([f"03-{r.randint(1000, 9999)}-{r.randint(1000, 9999)}", f"090-{r.randint(1000, 9999)}-{r.randint(1000, 9999)}",
                     f"06-{r.randint(1000, 9999)}-{r.randint(1000, 9999)}", f"+81-3-{r.randint(1000, 9999)}-{r.randint(1000, 9999)}"])


def email(r):
    w = "".join(r.choice(string.ascii_lowercase) for _ in range(r.randint(4, 9)))
    return f"{w}.{r.randint(1, 99)}@{r.choice(['example', 'mail', 'corp'])}.{r.choice(['com', 'co.jp', 'vn'])}"


def url(r):
    w = "".join(r.choice(string.ascii_lowercase) for _ in range(r.randint(4, 9)))
    return f"https://{w}.example.com/{r.choice(['a', 'docs', 'u'])}/{r.randint(1, 9999)}?q={r.randint(1, 99)}"


# --- positives -------------------------------------------------------------
# Each template renders one paragraph in the target language. {v} is the planted value.
# Numbers that need context carry a context word on the same line or on the previous line.
CTX = {
    "vn_cccd": {"en": "ID number", "vi": "CCCD", "ja": "ID number"},
    "vn_phone": {"en": "phone", "vi": "số điện thoại", "ja": "電話"},
    "jp_phone": {"en": "tel", "vi": "SĐT", "ja": "電話"},
}
FRAME = {
    "en": "Please keep a record of the following item for the audit.",
    "vi": "Vui lòng lưu lại thông tin sau đây để đối chiếu và kiểm tra.",
    "ja": "監査のために次の情報を記録してください。",
}


def _value(rule, r):
    return {"email": email, "url": url, "credit_card": luhn_card, "iban": iban, "vn_cccd": cccd, "vn_phone": vn_phone,
            "jp_phone": jp_phone, "jp_my_number": my_number, "jp_postal": None}[rule](r) if rule != "jp_postal" else f"{r.randint(100, 999)}-{r.randint(1000, 9999)}"


def positive(rule, lang, r):
    v = _value(rule, r)
    f = FRAME[lang]
    if rule in CTX:
        c = CTX[rule][lang]
        return r.choice([f"{f} {c}: {v}.", f"{f}\n{c}\n{v}", f"{c} {v} - {f}"]), v
    if rule == "jp_postal":
        if lang == "ja" and r.random() < 0.5:
            return f"{f} 郵便番号 {v}", v
        v = "〒" + v
    if rule == "credit_card" and r.random() < 0.5:
        v = " ".join(v[i:i + 4] for i in range(0, 16, 4))
    return r.choice([f"{f} {v}.", f"{v} {f}", f"{f}\n{v}"]), v


def positives(rule, lang, n=N, seed=SEED):
    r = random.Random(f"{seed}-{rule}-{lang}")
    return [positive(rule, lang, r) for _ in range(n)]


# --- hard negatives: nothing here may be flagged ----------------------------
def negatives(n=N * 3, seed=SEED):
    r = random.Random(f"{seed}-neg")
    out = []
    for i in range(n):
        k = i % 12
        if k == 0:
            s = f"Order #{r.randint(10**7, 10**8)} shipped on 2024-{r.randint(1, 12):02d}-{r.randint(1, 28):02d}."
        elif k == 1:
            s = f"Total: ${r.randint(1, 99)},{r.randint(100, 999)}.{r.randint(10, 99)} (incl. tax)"
        elif k == 2:
            s = f"Invoice {bad_luhn(r)} was issued by the finance team."
        elif k == 3:
            s = f"Mã đơn hàng {my_number(r, False)} đã được xử lý hôm nay."
        elif k == 4:
            s = f"注文番号 {my_number(r, False)} は昨日出荷されました。"
        elif k == 5:
            s = f"Reference {iban(r, False)} appears in the log."
        elif k == 6:
            s = f"Version {r.randint(1, 9)}.{r.randint(0, 20)}.{r.randint(0, 99)} released at {r.randint(0, 23):02d}:{r.randint(0, 59):02d}."
        elif k == 7:
            v = cccd(r)  # 12 digits, no context: must not satisfy My Number
            while _my_ok(v):
                v = cccd(r)
            s = f"Tracking {v} 追跡"
        elif k == 8:
            s = f"Ngày {r.randint(1, 28)}/{r.randint(1, 12)}/2024, giá {r.randint(1, 99)}.000đ"
        elif k == 9:
            s = f"今日は{r.randint(1, 12)}月{r.randint(1, 28)}日、価格は{r.randint(100, 9999)}円です。"
        elif k == 10:
            s = f"Part {r.randint(100, 999)}-{r.randint(1000, 9999)} and rev {r.randint(1, 99)}-{r.randint(1, 99)}"
        else:
            s = f"The ratio is {r.randint(1, 99)}@{r.randint(1, 9)}x and see section {r.randint(1, 9)}.{r.randint(1, 9)}."
        out.append(s)
    return out


def _my_ok(s):
    import re
    for m in re.findall(r"\d{12}", s):
        w = [6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2]
        rem = sum(int(a) * b for a, b in zip(m[:11], w)) % 11
        if int(m[11]) == (0 if rem <= 1 else 11 - rem):
            return True
    return False


# --- secrets -----------------------------------------------------------------
B64 = string.ascii_letters + string.digits + "+/"
ALNUM = string.ascii_letters + string.digits


def _r(r, alpha, n):
    return "".join(r.choice(alpha) for _ in range(n))


def _jwt(r):
    import base64
    import json
    enc = lambda o: base64.urlsafe_b64encode(json.dumps(o).encode()).decode().rstrip("=")  # noqa: E731
    return enc({"alg": "HS256", "typ": "JWT"}) + "." + enc({"sub": _r(r, ALNUM, 8), "iat": r.randint(10**9, 2 * 10**9)}) + "." + _r(r, ALNUM, 43)


def secrets(n=10, seed=SEED):
    """[(label, filename, text, planted_value)]. Each is wrapped in innocuous prose or code."""
    r = random.Random(f"{seed}-sec")
    out = []
    for i in range(n):
        vals = {
            "aws": ("txt", "AKIA" + _r(r, string.ascii_uppercase + "234567", 16)),
            "private_key": ("txt", "-----BEGIN RSA PRIVATE KEY-----"),
            "jwt": ("txt", _jwt(r)),
            "github": ("txt", "ghp_" + _r(r, ALNUM, 36)),
            "slack": ("txt", f"xoxb-{r.randint(10**9, 10**10)}-{r.randint(10**9, 10**10)}-" + _r(r, ALNUM, 24)),
            "stripe": ("txt", "sk_live_" + _r(r, ALNUM, 24)),
            "basic_auth": ("txt", f"https://svc{i}:" + _r(r, ALNUM, 14) + "@db.internal.example.com/app"),
            "azure": ("txt", "AccountKey=" + _r(r, B64, 86) + "=="),
            "openai": ("txt", "sk-" + _r(r, ALNUM + "_-", r.randint(30, 50))),
            "anthropic": ("txt", "sk-ant-" + _r(r, ALNUM + "_-", r.randint(30, 60))),
            "google": ("txt", "AIza" + _r(r, ALNUM + "_-", 35)),
        }
        for label, (ext, v) in vals.items():
            frame = r.choice(["Here is the config I used: {v} please rotate.", "token = {v}", "Authorization note\n{v}\nend", "# {v}"])
            text = frame.format(v=v)
            if label == "private_key":
                text = f"{v}\n{_r(r, B64, 64)}\n-----END RSA PRIVATE KEY-----\n"
            out.append((label, f"{label}_{i}.{ext}", text + "\n", v))
        kw = _r(r, ALNUM, 16) + "9!"
        out.append(("keyword_py", f"kw_{i}.py", f'DB_PASSWORD = "{kw}"\n', kw))
        out.append(("keyword_yaml", f"kw_{i}.yaml", f"db:\n  password: {kw}\n", kw))
        # entropy: neutral names so only the entropy plugins can find them (raw code/config only)
        b64 = _r(r, B64, 44)
        out.append(("entropy_b64_py", f"b64_{i}.py", f'blob = "{b64}"\n', b64))
        out.append(("entropy_b64_json", f"b64_{i}.json", '{"data": "%s"}\n' % b64, b64))
        hx = _r(r, "0123456789abcdef", 40)
        out.append(("entropy_hex_env", f"hex_{i}.env", f"BLOB={hx}\n", hx))
    return out


def entropy_negatives(n=300, seed=SEED):
    """Code/config lines that are not secrets."""
    r = random.Random(f"{seed}-eneg")
    words = ["parse", "config", "handler", "request", "response", "buffer", "stream", "client", "factory", "manager", "service", "adapter"]
    out = []
    for i in range(n):
        k = i % 5
        if k == 0:
            s = f'name = "{"".join(r.choice(words).title() for _ in range(4))}"'
        elif k == 1:
            s = f'import {".".join(r.choice(words) for _ in range(3))}'
        elif k == 2:
            s = f'path = "/usr/local/lib/{r.choice(words)}/{r.choice(words)}/{r.choice(words)}.so"'
        elif k == 3:
            s = f'title = "{" ".join(r.choice(words) for _ in range(6))}"'
        else:
            s = f'url_name = "{"-".join(r.choice(words) for _ in range(5))}"'
        out.append(s + "\n")
    return out


def secret_hard_negatives(n=20, seed=SEED):
    """[(class, filename, text)]: non-secret high-entropy-looking strings in code. Quoted, as in real source."""
    import base64
    import uuid
    r = random.Random(f"{seed}-shneg")
    out = []
    for i in range(n):
        png = base64.b64encode(bytes(r.randrange(256) for _ in range(150))).decode()
        rows = {
            "uuid": f'request_id = "{uuid.UUID(int=r.getrandbits(128), version=4)}"',
            "sha1": f'commit = "{_r(r, "0123456789abcdef", 40)}"',
            "sha256": f'digest = "{_r(r, "0123456789abcdef", 64)}"',
            "data_uri": f'icon = "data:image/png;base64,{png}"',
            "spreadsheet_id": f'SHEET_ID = "{_r(r, ALNUM + "_-", 44)}"',
        }
        for cls, line in rows.items():
            out.append((cls, f"{cls}_{i}.py", line + "\n"))
    return out


# --- report ------------------------------------------------------------------
def pii_metrics():
    import pii_rules
    rows = []
    neg = negatives()
    fp = {t: 0 for t in RULES}
    clean = 0
    for s in neg:
        found = {f[0] for f in pii_rules.find_pii(s)}
        clean += not found
        for t in found:
            fp[t] += 1
    for rule in RULES:
        for lang in LANGS:
            ps = positives(rule, lang)
            tp = sum(any(f[0] == rule and f[3] == lang for f in pii_rules.find_pii(t)) for t, _ in ps)
            rows.append((rule, lang, tp / len(ps), tp, len(ps)))
    prec = {t: None for t in RULES}
    for rule in RULES:
        tp = sum(row[3] for row in rows if row[0] == rule)
        prec[rule] = tp / (tp + fp[rule]) if tp + fp[rule] else 1.0
    return rows, prec, fp, clean / len(neg), len(neg)


def secret_metrics():
    import tempfile
    import scan
    planted = secrets()
    hn = secret_hard_negatives()

    def run(files):
        with tempfile.TemporaryDirectory() as d:
            for name, text in files:
                Path(d, name).write_text(text, encoding="utf-8")
            return {f["path"]: f["status"] for f in scan.scan_dir(Path(d).resolve())["files"]}
    st = run([(n, t) for _, n, t, _ in planted])
    tp = sum(st[n] == "secret_blocked" for _, n, _, _ in planted)
    st = run([(n, t) for _, n, t in hn])
    fp = {}
    for c, n, _ in hn:
        a = fp.setdefault(c, [0, 0])
        a[0] += st[n] == "secret_blocked"
        a[1] += 1
    return tp, len(planted), fp


if __name__ == "__main__":
    if "--report" in sys.argv:
        rows, prec, fp, negrate, nneg = pii_metrics()
        print("rule,lang,recall,tp,n")
        for row in rows:
            print(f"{row[0]},{row[1]},{row[2]:.4f},{row[3]},{row[4]}")
        print("rule,precision(vs hard negatives),false_positives")
        for t in RULES:
            print(f"{t},{prec[t]:.4f},{fp[t]}")
        print(f"hard-negative clean rate: {negrate:.4f} over {nneg}")
        tp, n, fp = secret_metrics()
        print(f"secret recall: {tp}/{n}")
        for c, (a, b) in fp.items():
            print(f"secret false-positive {c}: {a}/{b}")
