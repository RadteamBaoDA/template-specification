# Spec update r7-r10 report (EN only, uncommitted)

Files: `specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md` (FA, 1.3 -> 1.4) and `.../2026-12-09-code-wiki-generation-algorithms.en.md` (GA, 1.3 -> 1.4). VI files not touched. Both files are LF.

## FA new IDs
- FA-SIG-12..16 (§1): navigation sniffer, control wrappers, enable-condition polarity prop, operand origin tags, stored provenance by write sites.
- FA-UC-28..37 (§4.1): stored-data checks (table C), pre-empted rows and twin merge, status of an exception row, redirect row, template writes, fresh identity, dominance and dead guards, remap per use case, shown-text binding, schema size bounds.
- FA-SCR-07 (§4.2): Enabled/Disabled cells.
- FA-RUL-15..19 (§4.3): rule merge, Field Limits owner key, operand origin in statements, restated and dedupe clauses, multi-rule rows.
- FA-STM-08, 09 (§4.4): states and order, from-state by dominance.
- FA-TST-04 (§4.6): scenario additions and escaped boundary rows.
- FA-PRF-15, 16 (§5): presentation by code, escaping of boundary rows (security fix).
- AC-116..AC-133 (§7).
- §8: rows 5, 6 = D-39 (fresh identity, reverses the earlier "no sound rule"), D-40 (rules are for accuracy; completeness restored only by narrowing); Q-FA-1 updated; Q-FA-10..13 added (template goals, rewording drops a qualifier, data-dependent reachability, invariant raises), all marked "no sound rule".
- Appendix A.4 added (rounds 7-10 table, element groups, how to read, remaining causes, closing line for the controller).
- Header: Version 1.4 + change note.

## GA new IDs / sections
- §6.2 packing paragraph; §7 "Prompt cap (1.4)"; §8 "Writing rules added in 1.4" (rules 1-3: fact block, writer hints, output-limit continuation).
- §10 checks 4..21 (names, fact-key rewrite, meta by clause, duplicates, tidy pass, orphan Sources, dangling text, raise claims, call pairs, exclusivity, zero callers, not-stored, endpoint counts, attribution and symbol lists, guard exit wording, Sources lines, internal labels, removal log) plus the decision paragraph D-41 (proposed).
- New §13 "Acceptance tests added in 1.4": AC-134..AC-150 (each with a must-not-fire case). AC numbers continue after FA's AC-133 (shared namespace).
- Appendix A.4 added (slice 4/7/8/9 table, how to read, remaining W by cause, closing line for the controller).
- Header: Version 1.4 + change note naming the decision "meaning checks remove only when the source contradicts the sentence; when the source cannot be read, keep it".

## Marked (unverified)
- FA-SIG-12 navigation diagram not drawn on the slice (3 edges, none from a feature screen).
- FA-UC-36 "—" in Shown cells; full-repository run would fill them; none was made in rounds 7-10.
- FA-SCR-07 whole-expression rule, FA-RUL-17 `x is None` wording, FA-RUL-19 multi-rule row, A.4 remap narrowing (X7 items): built, brief only, no audit read them.
- GA checks 7 (0.8 rule), 10 (new openers), 13 (path form), 14, 15, 16 (all Y10, no audit; Y10 report is still "IN PROGRESS"), 11 and 17 (did not fire in slice 9), 12 (one case left on purpose).
- GA A.4: prompt cap not measured with a smaller context window.

## Marked (author's call)
- FA-UC-28 cost of the stored-data table; FA-RUL-15 duplicate-looking rules accepted; D-40; D-41 (GA §10).

## Concerns
- D-39/D-40 (FA) and D-41 (GA) are my choice of numbers; the main spec uses D up to D-38 (FA proposed D-37, D-38). Owner must confirm numbering.
- X7 and Y10 are described from briefs (X7 has no report, Y10 report is a stub). If their final behaviour differs, FA-UC-35 (narrowing), FA-RUL-17/19, FA-SCR-07 and GA checks 13-16 need a check.
- Slice 4 false removals were not measured (no removal log); shown as "not measured".
- Round 8 old-type W: audit table says 19 (2.6 %); ledger text rounded the same. Round 8 "W 36" = 3.5 %. Numbers copied from the audit tables.
- FA-UC-30/31/32 wording of the redirect row follows X4 item 2g ("any of the n checks of this step fails"), not the X2 draft ("the step fails (n checks)").
- Both brief items "FA-UC-22 dead guards by same-name truthiness" went into FA-UC-34, not into FA-UC-22 (IDs never edited).
