# Fix wave R — developer wiki (engine v2): no invented diagram edges, no invented identifiers

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. Your files: `validate.py`, `writer.py`,
`generated.py`, `context.py`, `engine_v2.py`, new modules you add. Two other workers are editing
`fn_usecases.py`, `fn_pages.py`, `fn_matrix.py`, `graph.py`, `parsers.py`, `labels.py`, `brief.py`, `guards.py`,
`fn_phrase.py`, `fn_rules.py`, `rollup.py`, `llm.py`, `textutil.py` right now: do not edit those (you may import
from them); a failing test in their area is theirs. Never edit `extract.py`, `run.py`. Tests:
`tests/backend/understanding/test_und_fixwave_r.py` (new). Python 3.11 in the image: no nested same-type quotes
inside f-strings. No new model call kinds. Change an existing assertion only where this brief changes the
behaviour it pins; list each in the report.

## Evidence

Audit `d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-v2.md`
(pages in `…/umwelt-os/slice2-design_pages/`, wiki JSON `…/umwelt-os/slice2-design_wiki.json`; source at
`~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`, read only): 93.3 % of statements correct, 3.5 % wrong; the wrong ones
are diagram edges that do not exist, identifiers that do not exist, and meta-text.

## R1 — diagram edges between components exist in the graph

`architecture.md` draws four web edges that no import supports and misses the one real import
(`apps/web/src/modules/goals/types.ts:3` imports from tasks); `component--core-auth.md` draws
`routes.py -> require_owner`, never used there. Rule (validation, plain code), for every Mermaid `flowchart` /
`graph` block of a page:

- Map each node to a known thing by its label or id: a component (name or key), a file of the snapshot (path or
  base name, unique), or a function (name, unique within the page's allowed files). Unmapped nodes are left alone.
- An edge whose two ends are both mapped must be backed by the Understanding: component -> component needs at
  least one import or resolved call between files of the two components (either direction counts only in the
  drawn direction); file -> file needs an import or call; file/function -> function needs a call edge or an
  import of that name by that file. An edge without backing is removed from the block; removed edges are counted
  in the page's validation result (`diagram_edges_removed`).
- When the page's context holds component-level edges that the block does not draw, nothing is added (no
  invention by code either), but the code-generated component diagram (A8, `generated.py`) must contain every
  real component edge of the page's scope — check that it does for the goals -> tasks web import and fix if not.
- A block left with no edge is dropped, with the existing "diagram removed" note.

## R2 — identifiers in code spans exist in the repository

Invented names: `auth_session_invalid`, `account_deletion.invariant_account_workspace`,
`read_deletion_operation_by_receipt`, `read_by_id`, job `account_deletion.recover_sweep`, `GoalService` used as
"the facade the routes run through". Rule (validation): every code span (single backticks) in a page that looks
like an identifier, dotted name, path, route or error code (regex: starts with a letter, `_` or `/`, at least 3
characters, no spaces unless it starts with an HTTP method) must occur in the snapshot: as a known path, a known
function/class name of the Understanding, or literally in the text of one of the page's allowed files (read the
files; whole-token match; for a dotted name, the last segment must occur and at least one other segment).
A span that fails: its sentence (or table row, or list item) is removed and counted
(`unknown_identifiers_removed`), reusing the removal path that out-of-scope citations already use. Spans inside
fenced code blocks are not checked. Common words that are not identifiers (`true`, `null`, HTTP status numbers,
shell commands of configuration pages listed in the page's allowed files) must not trigger: when the token is
found anywhere in the page's allowed files, it passes.

## R3 — no meta-text, no cut lines

Remove from a page before validation: lines where the model talks about its task ("Here is the page",
"I'll write", "Note: the context does not…", "As requested"), and a last line that ends mid-word or mid-table-row
(no terminal punctuation, pipe count differs from the table header). Count as `meta_lines_removed`.
Look at the 7 audited pages for the actual meta-text and truncated lines and make the patterns match those.

## Acceptance (offline)

With the saved wiki JSON `slice2-design_wiki.json` and an Understanding rebuilt from the extraction cache for the
slice (`tasks,goals,auth,account,en-us`; scripts of earlier workers in
`C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` `offline_*.py`; read the cache or a copy
only, never write to `~/.adalflow/wikicache/understanding`; no docker, no real model): run the new validation
over the 7 audited pages and report per page: diagram edges removed (list them), identifiers removed (list them),
meta lines removed — and for each of the audit's ten wrong statements whether it is now removed. Also list what
was removed that the audit had marked CORRECT (false removals) — the rules must be tightened until that list is
short, and what remains goes in the report.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` (408 before this wave; other
  workers add tests meanwhile).
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-r-report.md`:
status, test summary lines, per item what changed (file:line), the acceptance lists, changed assertions, not
verified / not done. Final message to the controller: status, test lines, acceptance table, concerns — under 30
lines. Do not leave background processes running.
