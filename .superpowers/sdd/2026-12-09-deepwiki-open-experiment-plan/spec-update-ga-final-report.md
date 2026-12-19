# Spec update GA final report (EN only, uncommitted)

File: `specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md` (version kept at 1.4). No VI, FA, main spec or code touched. File is LF.

## Sections touched
- Header: version cell, Change note 1.4 extended (one paragraph): waves Y10 to Y13, slices 10 to 13, checks changed, check 22, AC-154..AC-166, results and the "bar met once" statement.
- §6.3: component title line points to the directory (§9).
- §9: new "Component display path" paragraph (before the Glossary paragraph).
- §10: check 2 (containment), intro of "Checks added in 1.4", D-41 paragraph (whole-run flag, Y11 D-3, new false-removal counts), checks 4, 6, 7, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21 (text and audit lines), new check 22, "Limit" paragraph.
- §13: AC-154..AC-166 appended (one per new or changed rule, each with a must-not-fire case from the audits' false removals); namespace note (AC-151..153 are FA).
- Appendix A.4: intro, rows slice 10, 11, 12 and "slice 13" (all "pending"), point 5 updated, new points 6 to 8 (trend, false-removal causes table, model paraphrase, W causes of slice 12 by sound rule), closing line "Result of slice 13: pending".

## IDs added
- Check 22 (Triggers). Component display path rule (§9, no number). AC-154..AC-166. No existing ID renumbered.

## (unverified) marks removed
- Check 12 "reconciles" family: verb check fired rightly 3 times (slice 11 #49, slice 12 #30, #31).
- Check 15 (not stored), base rule: fired rightly in slice 12 (#60).
- Check 16 (endpoint counts): 3 of 3 right (slices 10, 11, 12: account page).
- Check 10 openers: slice 9 opener cases gone in slice 10; slice 12 chain removal right; page-subject false removals (slice 11) did not recur.
- Check 18 (guard silence): no mark; fired in slice 12, one removal right, one right-as-V; costs stated.

## (unverified) marks kept or added, with reason
- Check 7, 0.8 rule: all 10 duplicate removals right, but audits do not say which came from the 0.8 rule.
- Check 9 (citations of orphan lines for identifier, call-pair and duplicate removals): not changed, not read.
- Check 10, extension to every removal path (Y13): replay only.
- Check 11 (raise): no raise unit fired in slices 9 to 12 (mark kept, wording unchanged).
- Check 12, Y13 verb precision rules: replay only.
- Check 13 (exclusivity): never fired live (importers outside the snapshot).
- Check 14 (zero callers): slices 10 to 12 were partial runs; replay of slice 9 only.
- Check 15, "rather than / instead of" form (Y12): replay only.
- Check 17 (attribution): no unit fired in slices 9 to 12.
- Check 20, section-anchor cites (Y13): replay only.
- Check 22, Y13 keep rules: replay only; "to + verb" noted as broad.
- §9 display path, title and index-label change (Y13): no live run.

## Concerns for the controller
- Y11 brief says Sources lines never move; the code (Y12) never moves a line up but still allows a move down to the paragraph that names its functions. The text follows the code, not the brief wording "never earlier or later".
- Slice 13 row and points 6 and 7 of A.4 need the controller's numbers; wave Y13 effect on live text is not stated.
- The Y11 D-3 deviation (keeps names under external packages too) is written into D-41 as part (b); D-41 remains "proposed; author's call" and the whole-run flag (excluded_dirs does not make a run partial) is marked author's call.
- VI file is now out of step with EN (not touched, as instructed).
