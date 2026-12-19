# VI sync report: functional-algorithms

Status: done. VI rewritten to EN 1.4 (version cell 1.4, change notes translated).

Counts: EN 769 lines (wc -l), VI 769 lines (wc -l); old VI was 628. Reused old VI lines for unchanged content; translated new or changed lines: header line 6, FA-SIG-12..16, FA-UC-28..37, FA-SCR-07, FA-RUL-15..25, FA-STM-08..10, FA-TST-04, FA-PRF-15..16, AC-116..133, AC-151..153, AC-167..172, section 8 rows 5-6, Q-FA-1 (updated), Q-FA-10..15, Appendix A.4 (new).

Checks (script, chk.py in scratchpad):
1. wc -l: EN 769 = VI 769.
2. Line kinds (#, |, "- ", number+".", fence): 0 mismatches over all lines.
3. Requirement IDs (FA|AC|D|Q|NFR|UI|AR-...) multiset: identical.
4. Inline code spans multiset: identical.
Extra: per-line comparison of numbers, IDs and code spans for every line pair shows only punctuation-level differences (line 6 carries old VI text), no drift.

Not aligned / caveats: none. The old EN 1.3 text is not available (git HEAD EN is a different layout), so unchanged-line reuse relied on ID/heading match plus the per-line number/ID/code-span comparison; wording-only changes in reused lines with no numbers/IDs/spans could not be machine-verified. File is LF, UTF-8, no BOM.
