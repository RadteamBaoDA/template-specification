"""Map an [H] c1..c8 harness tree onto an ACHL package draft (stdlib only).

Mapping follows design §6.2. Anything outside it is reported as kind "unknown" (held by the BE).
Scripts, plugins and sub-agents are reported as kind "code" (R3, rejected by the BE).
"""
import hashlib
import re
from pathlib import Path

_SKILL = re.compile(r"skills/([a-z0-9][a-z0-9_\-]*)/SKILL\.md")
_CODE = ("scripts/", "plugin/", "sub_agents/")
_EXPERIENCE = re.compile(r"<experience>(.*?)</experience>", re.S)
_FIELD = re.compile(r"^(cue|lesson|evidence|confidence):\s*(.+?)\s*$", re.M)


_EXEC_EXT = (".py", ".sh", ".bash", ".js", ".mjs", ".cjs", ".ts", ".rb", ".pl", ".php", ".ps1",
             ".bat", ".cmd", ".exe", ".dll", ".so", ".jar", ".wasm")


def sha256_hex(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def kind_of(rel, text=""):
    if rel == "systemprompt.md":
        return "prompt"
    if rel == "tool_descriptions/tool_guidance.md":
        return "tool_guidance"
    if _SKILL.fullmatch(rel):
        return "skill"
    # Any executable is R3: code dirs, skill scripts, executable extensions, a shebang line.
    if (rel.startswith(_CODE) or "/scripts/" in rel or rel.lower().endswith(_EXEC_EXT)
            or text.startswith("#!")):
        return "code"
    return "unknown"


def _lists(guidance):
    lists = {}  # only keys actually present; absent ones inherit from the parent
    for line in guidance.splitlines():
        key, _, value = line.partition(":")
        if key.strip() in ("active", "deferred"):
            lists[key.strip()] = [v.strip() for v in value.split(",") if v.strip()]
    return lists


def _item_id(base, parent_entry, sha):
    if parent_entry is not None and parent_entry["sha256"] == sha:
        return parent_entry["id"]
    return f"{base}-{sha[:8]}"  # new or changed content is a new item; suffix avoids id clashes


def tree_to_draft(tree_dir, parent=None):
    """{"items": [...], "manifest": {...}, "diff": [...]} for every file under tree_dir.

    `parent` maps path -> {"id", "sha256"} of the parent release; unchanged items keep the
    parent's id so the BE does not see approved fragments as novel text.
    """
    root = Path(tree_dir)
    parent = parent or {}
    items, diff = [], []
    manifest = {}  # absent tool_guidance.md: omit the lists so the BE inherits the parent's
    for p in sorted(root.rglob("*")):
        if not p.is_file() or "__pycache__" in p.parts:
            continue
        rel = p.relative_to(root).as_posix()
        text = p.read_text(encoding="utf-8", errors="replace")
        kind = kind_of(rel, text)
        diff.append({"path": rel, "kind": kind})
        if kind in ("skill", "prompt"):
            sha = sha256_hex(text)
            base = _SKILL.fullmatch(rel).group(1) if kind == "skill" else "systemprompt"
            entry = parent.get(rel) if parent else None
            items.append({"id": _item_id(base, entry, sha), "kind": kind, "text": text,
                          "sha256": sha})
        elif kind == "tool_guidance":
            manifest.update(_lists(text))
    return {"items": items, "manifest": manifest, "diff": diff}


_LESSON_FIELD = re.compile(r"^(cue|lesson|evidence|confidence): (.*?)\n(?=(?:cue|lesson|evidence|confidence): |\Z)", re.M | re.S)


def lesson_from_item_text(text):
    """Inverse of the BE's lesson item rendering (`key: value\n` per field), multi-line values included; None unless
    cue, lesson and evidence are all present."""
    fields = {k: v for k, v in _LESSON_FIELD.findall(text or "")}
    if not all(fields.get(k) for k in ("cue", "lesson", "evidence")):
        return None
    return {k: fields.get(k, "") for k in ("cue", "lesson", "evidence", "confidence")}


def experience_to_lesson(experience_md):
    """cue/lesson/evidence/confidence from an [H] EXPERIENCE.md entry, or None (NO_ENTRY)."""
    if not experience_md or not experience_md.strip():
        return None
    m = _EXPERIENCE.search(experience_md)
    fields = dict(_FIELD.findall(m.group(1) if m else experience_md))
    if not all(fields.get(k) for k in ("cue", "lesson", "evidence")):
        return None
    return {k: fields.get(k, "") for k in ("cue", "lesson", "evidence", "confidence")}
