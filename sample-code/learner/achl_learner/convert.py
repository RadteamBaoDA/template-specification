"""Map an [H] c1..c8 harness tree onto an ACHL package draft (stdlib only).

Mapping follows design §6.2. Anything outside it is reported as kind "unknown" (held by the BE).
Scripts, plugins and sub-agents are reported as kind "code" (R3, rejected by the BE).
"""
import re
from pathlib import Path

_SKILL = re.compile(r"skills/([a-z0-9][a-z0-9_\-]*)/SKILL\.md")
_CODE = ("scripts/", "plugin/", "sub_agents/")
_EXPERIENCE = re.compile(r"<experience>(.*?)</experience>", re.S)
_FIELD = re.compile(r"^(cue|lesson|evidence|confidence):\s*(.+?)\s*$", re.M)


def kind_of(rel):
    if rel == "systemprompt.md":
        return "prompt"
    if rel == "tool_descriptions/tool_guidance.md":
        return "tool_guidance"
    if _SKILL.fullmatch(rel):
        return "skill"
    if rel.startswith(_CODE):
        return "code"
    return "unknown"


def _lists(guidance):
    lists = {"active": [], "deferred": []}
    for line in guidance.splitlines():
        key, _, value = line.partition(":")
        if key.strip() in lists:
            lists[key.strip()] = [v.strip() for v in value.split(",") if v.strip()]
    return lists


def tree_to_draft(tree_dir):
    """{"items": [...], "manifest": {...}, "diff": [...]} for every file under tree_dir."""
    root = Path(tree_dir)
    items, diff = [], []
    manifest = {"active": [], "deferred": []}
    for p in sorted(root.rglob("*")):
        if not p.is_file() or "__pycache__" in p.parts:
            continue
        rel = p.relative_to(root).as_posix()
        kind = kind_of(rel)
        diff.append({"path": rel, "kind": kind})
        if kind == "skill":
            name = _SKILL.fullmatch(rel).group(1)
            items.append({"id": name, "kind": "skill", "text": p.read_text(encoding="utf-8")})
        elif kind == "prompt":
            items.append({"id": "systemprompt", "kind": "prompt",
                          "text": p.read_text(encoding="utf-8")})
        elif kind == "tool_guidance":
            manifest.update(_lists(p.read_text(encoding="utf-8")))
    return {"items": items, "manifest": manifest, "diff": diff}


def experience_to_lesson(experience_md):
    """cue/lesson/evidence/confidence from an [H] EXPERIENCE.md entry, or None (NO_ENTRY)."""
    if not experience_md or not experience_md.strip():
        return None
    m = _EXPERIENCE.search(experience_md)
    fields = dict(_FIELD.findall(m.group(1) if m else experience_md))
    if not all(fields.get(k) for k in ("cue", "lesson", "evidence")):
        return None
    return {k: fields.get(k, "") for k in ("cue", "lesson", "evidence", "confidence")}
