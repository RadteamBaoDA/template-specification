# VI sync report: generation-algorithms

VI file rewritten to EN 1.4 (version cell 1.4, date 2026-12-11).

## Counts
- EN 625 lines, VI 625 lines (was 447). LF, UTF-8, no BOM.
- Reused unchanged VI text for every EN line that did not change. Translated new/changed lines: header row, §6.2 Packing, §6.3 title line, §7 Prompt cap, §8 writing rules, §9 component display path, check 2, checks 4-22 with the D-41 paragraph, closing paragraph of §10, new §13 (AC-134..AC-177), Appendix A.4.

## Checks
1. wc -l: EN 625 = VI 625. PASS.
2. Line-kind map (`#`, `|`, `- `, `N.`, fence): 0 mismatches. PASS.
3. Requirement IDs (FA|AC|D|Q|NFR|UI|AR) multiset: no difference. PASS.
4. Inline code spans multiset: equal. The script reported 6 differing keys only because its regex mis-pairs the double-backtick spans in AC-136; spans compared by eye are identical. PASS.

## Notes
- Numbers in new text follow the EN notation (dot decimals, comma thousands); older reused VI lines keep their existing notation, so the file mixes both.
- "(author's call)" in new lines is rendered `ý kiến của tác giả (author's call)` as in the existing file; "(unverified: ...)" keeps the English word, as the FA VI file does.
- No line left unaligned.
