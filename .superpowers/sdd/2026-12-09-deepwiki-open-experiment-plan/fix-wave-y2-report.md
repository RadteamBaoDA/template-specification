# Fix wave Y2 report

Status: DONE_WITH_CONCERNS

Tests: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 640 passed (before the wave: 608 passed; 22 new in `test_und_fixwave_y2.py`, the rest is other workers' additions). `git diff --stat HEAD -- api/services/wiki/content.py structure.py prompts.py` prints nothing. Files touched: `page_checks.py`, `validate.py`, `engine_v2.py`, `tests/backend/understanding/test_und_fixwave_y2.py`. `writer.py` not changed (its `_cut` cuts prompt items, not sentences; not the cutter the audit means).

## Per item

### 1. Tidy after removal and whole-sentence cutter
Real causes found:
- `_unit` and `_cut_line` split sentences at every `. ` / `! ` / `? `, including `e.g.`, `i.e.`, `vs.`, `cf.` and dots and `?` inside code spans. Result: "The helper runs e.g. `bad` on save. Next." lost "e.g." and left "The helper runs e.g." behind. Also `_cut_line` used a greedy regex that cut at the last such split, so "First sentence. Dropped e.g. `x` and" kept "Dropped e.g.".
- Removals never looked at what they left behind: a Sources line under a removed sentence stayed as an orphan group; empty items, empty table rows, empty tables and empty headings stayed.

Changes:
- `page_checks.py` `_sent_ends` (l.75) and `_split_sents` (l.89): one sentence splitter, ignoring code spans and Latin abbreviations. Used by `_unit`, `_cut_line` (now `ends`-based), `strip_meta`, `drop_duplicate_sentences`.
- `page_checks.py` `_remove_units` (l.430) with `_follow_cites` (l.411): one place for unit removal (replaces the tail of `check_identifiers` and is used by `check_call_pairs`). A removed whole prose line also takes the Sources lines that follow it (blank lines allowed), because those lines had no other prose above them.
- `page_checks.py` `tidy_after_removal` (l.825), `_next_removal` (l.764), `_line_kinds` (l.728): one run after all removing checks, called last in `validate._clean`. Removes: (1) citation lines with no prose above them (a group of Sources lines, blank lines allowed, belongs to the prose above; a table or diagram above is a caption and is kept; under a heading or at the page start it has no owner); (2) list items with no text or with only a citation; (3) table rows with an empty first cell or all cells empty; a table left with no data row goes with its lead-in line ending in `:`; (4) headings (not H1) with no content before the next heading of the same or higher level. Repeats until stable, then collapses blank runs.

Deviation: the brief reads "no sentence before it in its paragraph". Read literally (a blank line starts a new paragraph) the rule removed 174 citations on the 15 pages. Blank-line-separated Sources after prose is the normal style (132 cases in slice4), so I used "no prose above, skipping blank and citation lines".

### 2. Two-segment dotted names
Real cause: `_known` accepted `a.b` when both words existed anywhere in the repository (`goals.enabled`: `goals` and `enabled` occur in unrelated text).
Change: `page_checks.py` `_known` 2-segment branch (end of function) and `_members` (l.356): accepted when `a.b` occurs as written, or `b` is a method of a class/module named `a` (functions; module = file stem), or a field/method of a class declared in the text (`_DECL`, `_MEMBER`, l.~350), or a method of the class of a variable `a` (`a = Class(` / `a: Class`). File names still via `_FILE_EXT`. Route segments also accepted when the segment occurs literally (`accept-plan`), a false removal found in the replay.
Tests: `goals.enabled` removed (both words exist in the test repo); `obj.attr` via variable class, `module.func`, `Class.method`, `file.ext` kept; `inv.refund` removed.

### 3. Call-pair check
Real cause: none existed. New `check_call_pairs` (`page_checks.py` l.506) and `_calls_unbacked` (l.550), `_body` (l.489). Two known functions in code spans in one sentence, the words between them starting with a call verb (`calls|uses|invokes|delegates to|relies on|through|via`, optionally after `directly|also|it|and|...`, gap at most 60 characters). The sentence goes when g's name is not in f's body nor in the body of any function f's body names (by text, one more level). Unknown body range of f, g or a level-2 function keeps the sentence.
Deviation: the brief's bare verb test fired on nouns ("state-changing calls, such as"); the verb must start the gap.
Tests: direct call kept; call via one more level kept; not reached removed and logged; reverse direction; unknown range kept; no verb kept; noun "calls" kept.

### 4. Meta phrasings
Real cause: `_META_SENT` lacked "context reports" and "context also does"; `_META_SENT2` lacked the rest of the audit's escapes.
Change: `page_checks.py` `_META_SENT` (l.29; `the context (also)? reports|does not...`), `_META_SENT2` (l.35; `the text does not`, `it does not describe`, `this page describes|covers`, `(diagram|table|section|list) on this page`, `not documented/repeated here`, `already on the page`, `each row names`). The code-span guard still applies to `_META_SENT2`.
Test: all nine escaped phrasings removed; with a code span kept.

### 5. Removal log
`check_identifiers`, `check_call_pairs`, `check_diagrams`, `strip_meta`, `drop_duplicate_sentences`, `remove_bad`, `tidy_after_removal` take `log` and record `{check, text}`. `validate._clean` collects into `acc["units"]`; `Validation.removed_units` holds `{page, check, text}` (`validate.py` l.67, l.324, l.428). `engine_v2.py`: `_Out.units`, `removed_units_report` (l.117; cap `REMOVED_UNITS_CAP = 500`), report keys `removed_units` (capped) and `removed_units_total`.
Check names: `meta`, `duplicate`, `citation`, `identifier`, `call_pair`, `diagram`, `tidy`.

## Offline replay (15 saved slice4 pages, `slice4-design_pages/`)
Script: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/y2/replay_y2.py`. Output: `.../scratchpad/y2/removed_units.json` (every removed unit with page, check, text) and `after_<page>.md` next to it. Setup: repo snapshot `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`; Understanding with function and class names from a regex scan (`functions` 34907), no components, no edges (so `diagram` and `call_pair` could not fire on real structure); allowed labels = the page's own citation ranges (so citation removal is not tested).

Removed units (after Y2): meta 14, identifier 11, tidy 1, call_pair 0, diagram 0, citation 0, duplicate 0.
- identifier: `goals.enabled`, `goals.erasure_order`, `tasks.id`, `tasks.version` (config/overview tables and architecture:221, all invented per audit); the sentence with `apps/web/modules/tasks` (no such directory); the overview sentence with `AcceptPlanButton.onClick` (no such member in the repo; arguably a true claim phrased loosely).
- meta: the 14 sentences the audit listed as escaped (architecture:25/29/47, core-auth:98, modules-goals:77, modules-tasks:80, configuration:22, key_flows:32/43, overview:22).
- tidy: overview "## Build, Run and Configuration" orphan citation group (under a heading, no prose).

Spot status on the saved output (none of the 9 is fixed on the saved pages):
| # | Spot | Result |
|---|---|---|
| 1 | modules-tasks:146-150 orphan Sources | NOT FIXED on saved text: blank-separated citation lines under the seeding paragraph look like the normal style. The removal rule (follow-cites) prevents this when the removed prose was a whole line, in the pipeline; not verifiable on saved text |
| 2 | core-auth:203 Sources `dependencies.py:210-217` | NOT FIXED: directly under prose line 199 (same paragraph, no blank) |
| 3 | core-auth:212-216 vague summary with four Sources | NOT FIXED: no rule covers a summary sentence with citations |
| 4a | modules-goals:105 Sources | NOT FIXED: follows prose line 103 after a blank line (normal style) |
| 4b | modules-goals:116 Sources | NOT FIXED: caption of the table above (exempt) |
| 5 | modules-goals:152 `schemas.py:249-263` | NOT REPRODUCIBLE: the citation does not occur in the saved page (grep finds none) |
| 6 | key_flows:54 row with empty Source cell | NOT FIXED: brief rule covers an empty first cell or all cells, not an empty last cell |
| 7 | key_flows:147 lone unsourced sentence | NOT FIXED: no rule for unsourced prose |
| 8 | key_flows:84 garbled sentence | NOT FIXED: wording, no rule |
| 9 | architecture:104 heading residue | NOT FIXED: no code span, no rule |

## Changed assertions / golden differences
None changed in existing tests. Existing `test_und_fixwave_r`, `_y`, `_a` and `validate` tests pass unchanged.

## Not verified / not done
- Tests were written before the code, but I did not run them against the pre-change code to see them fail; the "fails without the change" property is argued, not observed.
- Replay used a regex-built name table, not the real Understanding (not saved for slice4). Diagram and call-pair checks did not fire on real structure.
- The duplicate check (Y7) had no hit on these pages.
- Spot 5 could not be replayed (see table).

## Needed from the other side
None.

## Concerns
- `page_checks.py`, `engine_v2.py` and the test file changed on disk while I worked (notices appeared; my edits were re-applied on top, nothing reverted). `page_checks.py` lost my `_DECL`/`_MEMBER` constants at one point (a failed scripted edit); they are present now and tests pass. Please check that no other worker is editing these files.
- Tidy-after-removal is strict about headings and table rows; in replay it touched one heading group only, but on real output with a real Understanding the call-pair and identifier removals could leave more empty sections than the replay shows.
- The removed sentences listed above are the risk to audit first (e.g. `AcceptPlanButton.onClick`, `apps/web/modules/tasks` sentence).
