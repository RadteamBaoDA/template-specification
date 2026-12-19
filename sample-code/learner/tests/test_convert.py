import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from achl_learner.convert import experience_to_lesson, tree_to_draft  # noqa: E402


def _write(root, files):
    for rel, text in files.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")


def test_convert_maps_components(tmp_path):
    _write(tmp_path, {
        "systemprompt.md": "be brief\n",
        "skills/doc-review/SKILL.md": "# review\n",
        "tool_descriptions/tool_guidance.md": "active: read,grep\ndeferred: bash\n",
        "notes.txt": "stray",
    })
    draft = tree_to_draft(tmp_path)
    kinds = {i["kind"]: i for i in draft["items"]}
    assert kinds["prompt"]["text"] == "be brief\n"
    assert kinds["skill"]["id"] == "doc-review"
    assert draft["manifest"] == {"active": ["read", "grep"], "deferred": ["bash"]}
    assert {"path": "notes.txt", "kind": "unknown"} in draft["diff"]


def test_convert_marks_scripts_as_code(tmp_path):
    _write(tmp_path, {
        "systemprompt.md": "x",
        "scripts/check.py": "print(1)\n",
        "plugin/hook.ts": "export {}\n",
        "sub_agents/helper/AGENT.md": "a\n",
    })
    draft = tree_to_draft(tmp_path)
    code = sorted(d["path"] for d in draft["diff"] if d["kind"] == "code")
    assert code == ["plugin/hook.ts", "scripts/check.py", "sub_agents/helper/AGENT.md"]
    assert all(i["kind"] != "code" for i in draft["items"])


def test_experience_to_lesson_parses_entry_and_rejects_no_entry():
    md = ("<experience>\ncue: When a ledger has credits\nlesson: Include both signs.\n"
          "evidence: row 3 changed the total\nconfidence: high\n</experience>")
    lesson = experience_to_lesson(md)
    assert lesson == {"cue": "When a ledger has credits", "lesson": "Include both signs.",
                      "evidence": "row 3 changed the total", "confidence": "high"}
    assert experience_to_lesson("NO_ENTRY") is None
