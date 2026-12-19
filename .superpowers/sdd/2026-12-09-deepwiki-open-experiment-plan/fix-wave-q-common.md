# Fix wave Q — common part (read first)

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. Never edit `extract.py`, `run.py`; extraction prompt
and `EXTRACT_PROMPT_VERSION` unchanged. Python 3.11 in the image: no nested same-type quotes inside f-strings.
Change an existing assertion only where your brief changes the behaviour it pins; list each in the report.

Two workers run this wave at the same time on disjoint files. Edit only the files your brief gives you; if you
need a change in a file of the other worker, write it in your report under "needed from the other side" and work
without it. Run only your own new test file while you work; run the whole suite once at the end and, if a test
outside your files fails, report it without fixing files that are not yours.

Evidence: fifth audit `d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round5.md`;
pages of the final slice run `…/umwelt-os/slice12-functional_pages/`, model `…/umwelt-os/slice12-functional_wiki.json`;
source `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS` (read only). For every item: reproduce the example offline
first, find the real cause, fix the cause; where the brief's guess is wrong, fix the real one and say so.

Offline acceptance: slice `tasks,goals,auth,account,en-us` from the extraction cache with a stub model; scripts of
previous workers in `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` (`offline_*.py`; reports
`fix-wave-{n,o,p}-report.md` next to this file say how they ran it). Read the cache or a copy only; never write
to `~/.adalflow/wikicache/understanding`; no docker, no real model. Do not leave background processes running.

Verify at the end:
- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` (408 before this wave).
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.

Report file: status, test summary lines, per item the real cause and what changed (file:line), acceptance
figures before/after, changed assertions / golden differences, not verified / not done, needed from the other
side. Final message to the controller: status, test lines, acceptance table, concerns — under 30 lines.
