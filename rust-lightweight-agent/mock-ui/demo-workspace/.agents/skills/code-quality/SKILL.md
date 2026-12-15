---
name: code-quality
description: Review Python utilities, inspect checklist references, fix bugs cleanly, and run unittest verification.
license: MIT
compatibility: Requires Python 3 and bash in the Linux sandbox
---

# Code Quality Skill

1. Create or update a step-by-step plan via `update_plan`.
2. Read `references/checklist.md` (relative to this skill directory) before modifying code.
3. Inspect the target `.py` modules and unit tests.
4. Apply minimal edits with `edit`, then run `bash` to execute `./.agents/skills/code-quality/scripts/check.sh` or `python3 -m unittest -v test_app.py`.
5. Mark all completed plan items as `done`.
