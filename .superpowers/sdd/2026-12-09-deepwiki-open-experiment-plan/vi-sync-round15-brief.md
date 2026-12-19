# VI sync — bring one VI companion in line with its EN 1.5 (round 15)

You sync ONE file pair (named in your dispatch):
- EN (source, normative, do not edit): `specification/code-wiki/2026-12-09-code-wiki-<name>.en.md`
- VI (target, rewrite): `specification/code-wiki/2026-12-09-code-wiki-<name>.vi.md`
Repo root: D:/Project/AIProject/template-specification. Read its CLAUDE.md first.

The VI file is at 1.4 (final round). EN is now 1.5: a "Change note 1.5, round 15" entry first in the Version cell, new rules or checks, ACs from AC-193, corrected open points and Appendix A.4 rows and points. Use `git diff HEAD -- <EN file>` to see exactly which EN lines changed. Only new or changed EN lines need translation. EN wins on any conflict.

## Rules (from CLAUDE.md)
- Same structure and line layout as EN: line N of VI translates line N of EN. Same headings, same IDs, same table rows and columns, same list items, same blank lines. When done, `wc -l` of VI equals `wc -l` of EN, and every heading line maps.
- Translate prose into natural Vietnamese. Keep byte-identical to EN: code blocks, inline code spans, YAML/JSON, identifiers, file paths, requirement IDs (FA-*, AC-*, D-*, Q-*, NFR-*, …), numbers and units, link targets, Mermaid, and technical terms the existing VI file keeps in English (look at how the current VI file renders them and stay consistent).
- Reuse the existing VI translation for any EN line whose content did not change (match by ID or heading, not by line number — EN grew). Translate only new or changed lines, and update the Version cell (header table) to 1.5 with the change notes translated.
- Bold markers, **(author's call)**, **(unverified)** and RFC 2119 keywords: keep the same marks; translate the words in parentheses the way the existing VI file does (check it).
- Describe the test repository only as "a web application" equivalent ("một ứng dụng web"); no names of people, no email.
- CRLF line endings on every line (both files are CRLF; no LF-only line, no double CR); UTF-8; no BOM.

## Check before you finish
1. `wc -l` EN = VI.
2. Every line starting with `#`, `|`, `- `, a number + `.`, or a code fence in EN has the matching kind on the same line in VI.
3. Every requirement ID that occurs in EN occurs in VI, same count (script it: extract `\b(FA|AC|D|Q|NFR|UI|AR)-[A-Z0-9-]+` from both and compare multisets).
4. Every inline code span in EN occurs in VI, same multiset.
Write the check output into your report.

## Report
Write `vi-sync-round15-<name>-report.md` in D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/: counts, check results, any line you could not align. Reply only with status and the four check results.
