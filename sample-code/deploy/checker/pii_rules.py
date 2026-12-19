"""Rule-based PII finder: regex + checksum + context words. Standard library only, no model (D-13).

Findings are (type, start, end, lang) offsets into the text. Matched values are never returned or logged.
"""
import bisect
import re

RULES_VERSION = "pii-rules-1"

# Context words (en, vi, ja). A number-only match without a checksum needs one on the same or previous line.
_CONTEXT = re.compile(
    r"(?<![A-Za-z])(?:ID number|phone|tel|card|IBAN)(?![A-Za-z])|CCCD|căn cước|CMND|số điện thoại|SĐT|マイナンバー|個人番号|電話|郵便番号",
    re.IGNORECASE,
)

_HIRA_KATA_CJK = re.compile("[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff]")
_VI = re.compile("[ăâđêôơưĂÂĐÊÔƠƯ\u0300-\u036f\u1ea0-\u1ef9]")


def lang_of(paragraph):
    if _HIRA_KATA_CJK.search(paragraph):
        return "ja"
    if _VI.search(paragraph):
        return "vi"
    return "en"


def _luhn(digits):
    t = 0
    for i, ch in enumerate(reversed(digits)):
        d = int(ch)
        if i % 2:
            d = d * 2 - 9 if d > 4 else d * 2
        t += d
    return t % 10 == 0


def _iban(s):
    s = s.replace(" ", "")
    if not 15 <= len(s) <= 34:
        return False
    return int("".join(str(int(c, 36)) for c in s[4:] + s[:4])) % 97 == 1


def _my_number(d):
    r = sum(int(a) * b for a, b in zip(d[:11], (6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2))) % 11
    return int(d[11]) == (0 if r <= 1 else 11 - r)


def _cccd(d):
    return 1 <= int(d[:3]) <= 96


_IBAN_SHAPE = re.compile(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b")

# (type, regex, checksum(match) -> bool | None, needs_context_when_unchecked)
# checksum None: no checksum exists, so a context word is required unless `bare` is True.
_NUM = [
    ("credit_card", re.compile(r"(?<![\w-])\d(?:[ -]?\d){12,18}(?![\w-])"), lambda m: _luhn(re.sub(r"\D", "", m)) and 13 <= len(re.sub(r"\D", "", m)) <= 19),
    ("iban", _IBAN_SHAPE, _iban),
    ("vn_cccd", re.compile(r"(?<!\d)\d{12}(?!\d)"), None),
    ("jp_my_number", re.compile(r"(?<!\d)\d{12}(?!\d)"), lambda m: _my_number(m)),
    ("vn_phone", re.compile(r"(?<![\d+])(?:\+84|0)[ .-]?[35789]\d(?:[ .-]?\d){7}(?!\d)"), None),
    ("jp_phone", re.compile(r"(?<![\d+-])(?:0\d{1,4}|\+81-\d{1,4})-\d{1,4}-\d{4}(?![\d-])"), None),
]
_BARE = [
    ("email", re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")),
    ("url", re.compile(r"(?:https?://|www\.)[^\s<>\"')\]]+", re.IGNORECASE)),
    ("jp_postal", re.compile(r"〒\d{3}-\d{4}(?![\d-])")),
]
_POSTAL_BARE = re.compile(r"(?<![\d-])\d{3}-\d{4}(?![\d-])")


def dedupe(findings):
    """Drop findings whose range overlaps an earlier (by start) finding of the same type."""
    out, last = [], {}
    for f in sorted(findings, key=lambda f: (f[1], f[0])):
        if last.get(f[0], -1) > f[1]:
            continue
        last[f[0]] = f[2]
        out.append(f)
    return out


def _paragraphs(text):
    pos = 0
    for part in re.split(r"(\n\s*\n)", text):
        yield pos, part
        pos += len(part)


def find_pii(text):
    """-> [(type, start, end, lang)] sorted by start. Offsets index into `text`."""
    line_starts = [0] + [m.end() for m in re.finditer(r"\n", text)]

    def has_context(pos):
        # same line or previous line
        i = max(0, bisect.bisect_right(line_starts, pos) - 1)
        lo = line_starts[i - 1] if i else 0
        hi = line_starts[i + 1] if i + 1 < len(line_starts) else len(text)
        return _CONTEXT.search(text, lo, hi) is not None

    out = []
    for base, para in _paragraphs(text):
        if not para.strip():
            continue
        lang = lang_of(para)

        def add(t, m):
            out.append((t, base + m.start(), base + m.end(), lang))

        for t, rx in _BARE:
            for m in rx.finditer(para):
                add(t, m)
        for m in _POSTAL_BARE.finditer(para):
            if has_context(base + m.start()):
                add("jp_postal", m)
        ibans = [m.span() for m in _IBAN_SHAPE.finditer(para)]  # digit runs inside an IBAN-shaped token are not cards
        for t, rx, check in _NUM:
            for m in rx.finditer(para):
                s = m.group(0)
                if t == "credit_card" and any(a < m.end() and m.start() < b for a, b in ibans):
                    continue
                if t == "vn_cccd" and not _cccd(s):
                    continue
                if t in ("credit_card", "jp_my_number", "vn_cccd") and len(set(re.sub(r"\D", "", s))) == 1:
                    continue  # 0000000000000 passes Luhn; all-same-digit is never a real number
                if check is not None and check(s) or has_context(base + m.start()):
                    add(t, m)
    return dedupe(out)
