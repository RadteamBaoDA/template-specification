# Spec update final round, FA part

File: specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md (EN only, version stays 1.4).

Ids added: FA-RUL-26 (qualifier kept), FA-RUL-27 (try/except-raises form), FA-UC-38 (condition-check step names the rule), Q-FA-16 (FA-RUL-23 fuller condition not stable), AC-178, AC-179, AC-180. Appendix A.4: round 14 row and point 15.
AC range used: AC-178..AC-180. Last FA AC: AC-180. GA continues at AC-181.

Changed existing: FA-RUL-23 (live effect not stable, Q-FA-16), Q-FA-10 (round 14: every sampled goal is the template), Q-FA-11 (partly resolved by FA-RUL-26), A.4 table of remaining causes untouched except points 10 and 14 (BR-GOA-91 resolved; Q-FA-11 partly resolved), header change note extended.

Unverified marks added: FA-RUL-23 / Q-FA-16 (cause not traced). Removed: none.
Note: the A.4 "remaining causes" table rows (lines for Q-FA-10/11) were not edited; they describe round 10.

# Spec update final round, GA part

File: specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md (EN only, version stays 1.4).

Ids added: checks 23 to 34 in §10 (new block "Checks added in the final round"): 23 wrong-file citation re-point, 24 silent-guard claim judged by the block, 25 count claim vs generated table, 26 export-list claim, 27 scope hint (prompt only), 28 ambiguous caller kept, 29 expression spans skipped by the identifier check, 30 file-attribution list, 31 paragraph-level "returns None" claim, 32 dangling referents (Within/Of/Among those, "this <noun>"), 33 blank-line runs, 34 "Not named in source" cell. AC-181..AC-192 (one per check, each with a must-not-fire case; AC-178..AC-180 are FA's).
Appendix A.4: table rows slice 14, 15, 16 (not audited), slice 17 (live), slice 17 after Z4 (replay estimate); point 10 updated (track closes on the Z4 replay estimate); new points 12 (slice 17 audit) and 13 (Z4 replay, residual W named); point 11 wording fixed (0 `apps/web/modules` in slices 15, 16, 17). Header change note extended; §13 intro mentions the AC split. The text says plainly that the Z4 numbers are a replay on pre-check pages, not a live run.

Unverified marks added: scope hint effect apart from the run (check 27 and point 13); no live run after Z4 (point 13). Removed: check 10 mark (Y13/Y14 chain, read live in slice 17), point 10 mark (no live run after Y14). Author's call marks added: check 23 (narrow scope), 24 (word-sharing), 31 (verb-stem heuristic), point 13 (closing on replay).

Line endings: the GA file has LF only (0 CR in the working tree and in HEAD), contrary to the brief's CRLF note. I kept LF on every line (no CR added). Convert to CRLF if the controller wants it, as was done for FA.
