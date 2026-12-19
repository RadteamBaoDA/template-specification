# Fix wave Z5 report
Status: DONE_WITH_CONCERNS. Suite: 1324 passed (baseline 1299 + 25 new in `tests/backend/understanding/test_und_fixwave_z5.py`). Gates: engine v1 diff empty; `no_html(_replacement` count 1; LF endings kept; no git writes.
Files: `page_checks.py`, `validate.py` (wiring only), new test file; tests edited: `test_und_fixwave_y14.py` (item 6), `test_und_fixwave_x12.py` (item 1).

## Items (marked `# Z5-n`)
1. Chains. #41 cause: X12's exemption lived only in `_map_sentences` and needed the same pronoun in both sentences; the guard's removed sentence has a named subject, and the chain ran in `_remove_units._dangling_after`. New `_own_follow_up` (same pronoun, or "It/They also ..." after a code-span subject; never "does so/the same/likewise/as well") used in `_map_sentences` and `_dangling_after`; the kept "It also" takes the removed sentence's code subject ("`_google_link_branch` also returns `None` ..."). #62: `strip_meta` no longer chains These/They/It when an earlier sentence of the line was kept ("Those sections", "Within those" etc. still chain).
2. `_label_sentence` drops a parenthesis the label emptied.
3. New `check_generalisations(md, snap)`: "each feature/module has ... web ... backend ..." removed when the snapshot has a `modules/<x>` folder without `apps/.../modules/<x>` or the reverse (silent when either side is empty or sides match, or the sentence says in view/run/context). Keeps the part before the claim when it is a real lead-in (index item), drops the whole sentence otherwise.
4. `_SILENT_CLAIM` += "reporting" in the without-X-an-error family, and "no failure signal".
5. New `check_soft_delete`: a clause "row/record is removed/deleted" in a sentence whose first code span names a function (all same-named definitions) that assigns a deleted column and calls no delete (decorator and comment lines ignored). Sentences that say soft/tombstone/deleted_at stay.
6. `_realign_run`: removed the Y14-4 undo loop (it undid a whole run when the last line had no better paragraph). A line still moves only with name evidence for the target.
7. Not done (not small and safe: dropping the stub leaves its Sources and the "five groups" promise either way).

## Replay (real `validate._clean`, pre_check_pages; scratchpad z5)
- slice13: 98 -> 100 entries; both new are `sources-merge` (two twin Sources lines merge after realign); 0 new text removals; no cite lost on any page.
- slice17: 80 -> 87; 6 new `sources-merge`; one guard removal widened ("This is a silent early return, not an error" -> plus ", so the caller receives no failure signal", the audit D wording, right); overview `:30` "Within those" still removed; no cite lost.
- slice18: 63 -> 68: #41 kept (renamed subject), #62 kept, `table:http_endpoints` leaves no "()", 3 generalisation removals (web goals :31, web tasks :24, index--architecture item, lead kept), web account `:122` "without reporting an error" removed, key_flows `:111` `delete_task` "row is removed" removed (soft_delete); key_flows `:164` `session.delete(owner)` and `:163` tombstone untouched; overview `:105` untouched; overview Main Flows and architecture Endpoints Sources lines realigned. One sentence changed check name only (architecture "It is a partial view" meta -> dangling, same removal). No cite lost.

## Concerns
1. `test_und_fixwave_y14.py::test_4_paragraph_line_...` expected no move for a line-before-paragraph layout with a twin last line; it is the same shape as architecture Endpoints, so it now asserts the moved-and-merged result.
2. `test_und_fixwave_x12.py::test_x12_3_chain_still_fires_after_a_named_subject` second sentence changed from "It also defines" to "It then defines" (an "It also" after a code subject is now kept by design).
3. Overview Main Flows: the last Sources line (goal routes) has no paragraph naming its functions (the stub "Goal flows run through ..." names none), so after realign it merges into the account-deletion paragraph's line; the goals cites stay on the page but under the wrong paragraph.
4. Item 7 left out. 5. No live run. 6. Where a removed sentence precedes a kept "It also", a mid-line removal now also eats the following space (no double space).
