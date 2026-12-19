# Spec update, EN only — FA 1.3 → 1.4 and GA 1.3 → 1.4 (rules from audit rounds 7–10)

Files to edit (EN only; do not touch the VI files):
- D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md (FA)
- D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md (GA)

Read D:/Project/AIProject/template-specification/CLAUDE.md first; it holds the spec conventions. Follow the existing documents exactly:
- bump Version to 1.4 and put a "Change note 1.4 (…)" first in the Version cell;
- never renumber existing IDs; append new ones after the last used number of each area. FA uses FA-SIG/FA-LBL/FA-UC/FA-RUL/FA-STM/FA-SCR/FA-DGM/FA-TST/FA-PRF/FA-BRF, AC-nn, Q-FA-n, D-n in §8. GA uses its own § numbering;
- RFC 2119 keywords;
- author's calls marked **(author's call)**;
- anything not confirmed by reading source marked **(unverified)**;
- plain English: short sentences, a term defined once and used the same way throughout.

## Sources (read them; do not invent results)
All in D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/:
- `progress.md`, the ledger. The sections from "Wave X1" and "Wave Y" onward through "Audit round 10" carry the rulings. Each "Ruling:" line is a decision with its cost.
- Briefs and reports. Functional: fix-wave-x1 … x6 (and x7, brief only). Developer: fix-wave-y … y9 (and y10, brief only), y8b.
- The audits, in D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/:
  - functional: accuracy-audit-slice-round7.md, round8, round9, round10;
  - developer: accuracy-audit-developer-slice4.md, slice7, slice8, slice9.

## What to write

### FA (functional)
1. Normative requirements for the product. Use one requirement per rule that survived the audits, in the right section (§1 signals, §4.1 use cases, §4.3 rules, §4.4 lifecycles, §4.2/§4.5 screens, §4.6 tests, §5 profile). The X1–X7 rules that must be covered:
   - **Stored data:** the stored-data checks table (rows C<n>, "Normally pre-empted by E<n>"); stored provenance by write sites.
   - **Status of an exception row:** validator 422 or remap, and unknown renders "—"; an unmapped exception gives 500 with the client fallback.
   - **Redirect row:** "Redirect to <location>".
   - **Template writes:** conditional writes in templates.
   - **Dominance:** from-states plus one-hop callers; dead guards by same-name truthiness only.
   - **Field Limits table:** the merge key includes the owner entity.
   - **Enabled/Disabled cells:** polarity comes from the source prop; the expression is never cut at a fixed operand count (X7 item 4).
   - **Navigation and controls:** the navigation sniffer; control wrappers.
   - **Fresh identity:** the fresh-identity gate (round-8 ruling).
   - **Shown text:** binds through the trigger component found by screen name and through the mutation's error value (via props, or a helper one import hop away); it is never borrowed from another screen. When nothing binds, the cell renders "—".
   - **Rule merge:** two raise sites merge only when message, status and normalised condition are all equal; each row's condition comes from the raise site on its own path; a response-model validator is never the twin of a request guard.
   - **Catch-and-reraise remap:** per use case; the remapped statement keeps the raise-site condition; a raw rule id is dropped from a use case's list only when every row of that rule is remapped AND the raised message differs (X7). The row's Rule cell and the list agree.
   - **Operand origin:** tags payload / db / other; "supplied/given/in the request" is refused for operands not tagged payload; two db reads give "changed between the first read and the locked read"; `x is None` after a read becomes "the <entity> is not found" (X7).
   - **Rule statements:** a restated "when" clause is dropped; a dedupe clause is dropped when the dedupe proof holds; a multi-rule row joins the rules' own "when" clauses with "or", and "If the condition is not met" is never emitted (X7).
   - **Lifecycles:** states, order edges with one hop into a helper, non-literal fields not taken as states.
   - **Placeholders:** route paths keep `{param}` inside code spans; doubled parentheses are fixed.
   - **Escaping:** repository text is escaped in every table cell, boundary-value rows included. This was a security fix: the boundary table rows were not escaped before.
2. Acceptance tests AC-nn, Given/When/Then, one per new requirement group. Take the concrete cases from the audits (anonymised: say "a web application", never the repository's name or paths, which matches how A.2 and A.3 describe it).
3. §8: decisions D-n for the round-8 fresh-identity ruling (it reverses an earlier "no sound rule"), and for "rules are for accuracy, completeness losses are restored only by narrowing". Also add or update the Q-FA open points listed as "no sound rule": template goal sentences, model rewordings that drop a qualifier, guards whose reachability depends on data, and invariant raises other than same-name truthiness.
4. Appendix A.4 "Results after 1.4 (audit rounds 7–10)":
   - a table of rounds 7–10: elements, C/W/V for all elements and for old element types (numbers exactly as in the audits);
   - "How to read it" points: the X3/X4 regressions and their fix in X5; W reaching 0 in round 10; where completeness was lost and restored;
   - the remaining causes, each marked "no sound rule";
   - a line on what the slice is (5 directories of the same web application) and the model (one small model for every call, max prompt under 8K).
   - Do NOT add a whole-repository run row: none was made in this round. Leave a final line "Results of the run after the last fixes (X7) are added below." — the controller fills it.

### GA (developer, engine v2, §10 A9 checks and §8 A7 writing)
1. Requirements for the Y–Y10 rules that survived:
   - **Prompt limits:** prompt cap 8000 with plan.B packing.
   - **Name checks:** dotted-name checks only when real; label_key resolution.
   - **Meta removal:** meta and clause-level meta removal, with the pattern list kept as data.
   - **Duplicates:** exact duplicates dropped; near-duplicates at Jaccard ≥ 0.9, or ≥ 0.8 with the same code spans (Y10).
   - **Tidy pass and orphans:** the tidy pass; orphan Sources lines; an emptied outline H2 is kept with "Not covered by the indexed sources.".
   - **Truncation:** a continuation call after an output-limit truncation, plus a cut back to the last complete unit; `truncated_tails` stores the cut text.
   - **Fact-key rewrite:** fact-key rewrite instead of removal, using the last real segment; catalogue i18n keys are kept as code spans.
   - **Writer hints:** write and read conditions, disabled expressions, guard exit kind, and test-only callers (with registrations and value references counting as callers, and a function's own definition, methods and def line not counting).
   - **Call-pair check:** "through/via"; verb families that fire only when neither the callees nor the body carry the stem or noun.
   - **Raise claims:** "X raises E" requires E in a raise statement; a does-not-raise claim is removed only after the body is read, with validators and except…raise counting as raises; when the body is unreadable, the sentence is kept.
   - **Exclusivity:** exclusivity claims, including path-form module names; a sentence is kept when the contradicting file is not indexed.
   - **Zero callers:** a zero-caller path removes the sentence that names it as the way.
   - **"Not stored" claims:** checked against model columns.
   - **Endpoint counts:** drop-only, on component pages, and only when the stated number is less than the count (Y10). Counts are never rewritten: the Y8 rewrite was withdrawn, because 2 of 2 fires were wrong.
   - **Dangling text:** dangling pronouns, ordinals and openers.
   - **Sources lines:** a Sources line carries only citations; it is aligned with its paragraph, and stacked or duplicate lines are merged; internal labels and `[context:none]` never reach a page.
2. AC-nn for each group, with a must-not-fire case: the false-removal guard is the main lesson.
3. Appendix A.4 "Results after 1.4":
   - a table of slice4, slice7, slice8 and slice9 with C/W/V, false removals and max prompt;
   - "How to read it": the measured cost of meaning checks (false removals 0 → 2 → 1 as the checks grew; count rewrite withdrawn); most W fixes in slice9 came from model rewording, not from checks;
   - the remaining W (about 1–2 %) is prose paraphrase with no sound rule;
   - the same final line as in FA for the controller.
   - In GA's change note, name the decision "meaning checks remove only when the source contradicts the sentence; when the source cannot be read, keep it".

## Report
Write a short report to spec-update-r7-r10-report.md in the sdd folder: the new IDs per file, the sections touched, and anything you marked (unverified) or (author's call). Return only the new ID ranges and your concerns. Do not dispatch subagents. Do not commit.
