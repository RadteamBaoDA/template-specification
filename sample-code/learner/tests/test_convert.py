import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from achl_learner.convert import experience_to_lesson, kind_of, tree_to_draft  # noqa: E402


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
    assert kinds["skill"]["id"].startswith("doc-review-")  # new item: base name + sha8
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


def test_absent_tool_guidance_omits_tool_lists(tmp_path):
    _write(tmp_path, {"systemprompt.md": "x"})
    assert tree_to_draft(tmp_path)["manifest"] == {}


def test_executables_are_code(tmp_path):
    assert kind_of("skills/x/scripts/run") == "code"
    assert kind_of("skills/x/helper.sh") == "code"
    assert kind_of("tools/run.py") == "code"
    assert kind_of("data/x.txt", "#!/bin/sh\necho\n") == "code"
    assert kind_of("notes.txt", "plain\n") == "unknown"
    _write(tmp_path, {"skills/x/SKILL.md": "s", "skills/x/scripts/a.sh": "echo\n",
                      "misc/tool": "#!/usr/bin/env python\n"})
    kinds = {d["path"]: d["kind"] for d in tree_to_draft(tmp_path)["diff"]}
    assert kinds["skills/x/scripts/a.sh"] == "code" and kinds["misc/tool"] == "code"


def test_item_ids_and_sha_round_trip(tmp_path):
    import hashlib
    parent = {"systemprompt.md": {"id": "office-base", "sha256": hashlib.sha256(b"base\n").hexdigest()},
              "skills/enum/SKILL.md": {"id": "enum@1",
                                       "sha256": hashlib.sha256(b"# e\n").hexdigest()}}
    _write(tmp_path, {"systemprompt.md": "base\n", "skills/enum/SKILL.md": "# e\n"})
    items = {i["kind"]: i for i in tree_to_draft(tmp_path, parent)["items"]}
    assert items["prompt"]["id"] == "office-base" and items["skill"]["id"] == "enum@1"
    assert items["skill"]["sha256"] == parent["skills/enum/SKILL.md"]["sha256"]
    (tmp_path / "skills/enum/SKILL.md").write_text("# edited\n", encoding="utf-8")
    items = {i["kind"]: i for i in tree_to_draft(tmp_path, parent)["items"]}
    assert items["skill"]["id"] != "enum@1" and items["prompt"]["id"] == "office-base"
    assert items["skill"]["sha256"] == hashlib.sha256(b"# edited\n").hexdigest()


def test_lists_only_when_line_present(tmp_path):
    _write(tmp_path, {"tool_descriptions/tool_guidance.md": ""})
    assert tree_to_draft(tmp_path)["manifest"] == {}
    _write(tmp_path, {"tool_descriptions/tool_guidance.md": "active: a, b\n"})
    assert tree_to_draft(tmp_path)["manifest"] == {"active": ["a", "b"]}


def test_new_item_id_does_not_collide_with_parent_id(tmp_path):
    import hashlib
    parent = {"systemprompt.md": {"id": "office-base",
                                  "sha256": hashlib.sha256(b"base\n").hexdigest()}}
    _write(tmp_path, {"systemprompt.md": "base\n", "skills/office-base/SKILL.md": "# n\n"})
    ids = [i["id"] for i in tree_to_draft(tmp_path, parent)["items"]]
    assert len(set(ids)) == 2 and "office-base" in ids
