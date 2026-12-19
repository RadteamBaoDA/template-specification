# Rules for every implementer (binding)

Repository: `d:/Project/AIProject/template-specification/deepwiki-open` (Python FastAPI project). Run all commands from that directory in Git Bash.

1. Read `plan-head.md` (in the same directory as this file) completely: goal, Global Constraints, planner's calls PC-n, file structure. Then read your task brief completely. The brief is your requirements; use its names, signatures and values verbatim.
2. Create or edit only the files your task lists. Earlier tasks' modules already exist under `api/services/wiki/understanding/`; read the ones your task consumes before you write code, and use their real names. Do not change their public names or behaviour. If you must add something to an earlier module, add it without breaking its tests and say so in the report.
3. Never edit: `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`.
4. Never run `git commit`, `git stash`, `git checkout`, `git reset`, `git restore`, `git clean`. Never install packages. Never open or print any `.env*` file. Never copy values from `api/config/*.json`.
5. Python is `.venv/Scripts/python`. Test commands are in `plan-head.md`.
6. Follow the task's steps in order: write the tests as given, run them and see them fail, implement, run them and see them pass. Where a test body in the brief contains `...`, complete it so that it checks what its comment and assertions describe. Do not change assertions or expected values. If an assertion cannot pass with a correct implementation of the brief, stop and report it; do not edit it and do not special-case the code to satisfy it.
7. New files are UTF-8 without BOM with LF line endings. On this Windows machine check it: `python -c "import sys; [print(f, open(f,'rb').read().count(b'\r')) for f in sys.argv[1:]]" <files>` must print 0 for each.
8. Other workers may be adding other modules and test files in the same directories at the same time. Ignore files that are not yours; if the full suite fails only in files that are not yours, say so and report your own files' result.
9. Do not start subagents. Do not write documentation files.
10. When done, run your task's test file(s) and then the full new suite. Write a full report to `task-<N>-report.md` in the same directory as this file: files created or edited, every deviation from the brief and why, final test output tail. Your final message must be short: status (DONE / DONE_WITH_CONCERNS / BLOCKED), the one-line pytest summary of your test file(s), and concerns or deviations in at most 5 lines.
