# Spec update, EN only — round 15: GA (waves X12-4 and Z5, live audits slice18 and slice19)

File to edit (EN only; do not touch VI files, FA or the main spec):
- GA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md

Read D:/Project/AIProject/template-specification/CLAUDE.md first (conventions). Version 1.4 was committed; bump the header to **1.5** (still "aligned with SPEC-CWIKI-001 v1.6") and put a new "Change note 1.5, round 15 (...)" entry FIRST in the Version cell. Never renumber IDs or check numbers; append. RFC 2119. **(author's call)** for author's calls; **(unverified)** for anything no live run or audit confirmed. Plain English, short sentences. Describe the test repository only as "a web application". No names of people, no email. The file is CRLF: keep CRLF (convert back if your tool writes LF).

ACs: shared namespace with FA; FA used AC-193..AC-195. GA's new ACs start at **AC-196**. Each new check gets one AC with a must-not-fire case. Update the namespace note at the top of §13 (it lists which ranges belong to which companion).

## Sources (read; do not invent)
In this folder: `progress.md` from the round-15 analysis entry to the end; `analysis-round15-brief.md`; `fix-wave-x12-report.md` (item X12-4 only), `fix-wave-z5-brief.md`, `fix-wave-z5-report.md`, `audit-developer-slice18-brief.md`, `audit-developer-slice19-brief.md`.
In D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/: `accuracy-audit-developer-slice18.md`, `accuracy-audit-developer-slice19.md`.

## GA changes
1. §10 new checks after check 34 (or extend the right existing check), from Z5 and X12-4; read the reports for exact behaviour:
   - X12-4: same-pronoun chain exemption in the dangling chain.
   - Z5 items 1-6: chain referent rule after strip_meta / own follow-up exemption ("It also ..." after a code-span subject is kept); no empty "()" after a label strip; "each feature has a web module and a backend module" generalisation check; `_SILENT_CLAIM` phrases "without reporting an error", "no failure signal"; soft-delete "row is removed" claim against code that only sets `deleted_at`; Sources realign (Y14-4 undo loop removed; a line moves only when the later paragraph names its cited functions). Item 7 (tail-cut stub) not built.
   Mark each with its live status from the slice19 audit: held live (#62 fix, no "()", item D, realign stable) or not exercised (generalisation, silent phrases, soft-delete: nothing to catch, no wrong fire) — the latter **(unverified)** live.
2. Scope hint (check 27): no measurable effect. Claims about un-indexed folders were 0 in slices 13-18, and wave Z1 had already removed `apps/web/modules` before Z3. Side effect: run-scope meta sentences rose from 0 to 16-18 per run. State it; mark the check's value **(unverified)** / candidate for removal **(author's call)**.
3. Appendix A.4 rows:
   - slice 18 (live, after Z4; full audit): 15 pages, n 961: C 87.3 % / W 1.04 % (10) / V 11.7 %; false removals 2 of 64; largest prompt: take from the audit or run report if stated, else "not recorded"; 211 s, citations 889, file and range 100 %.
   - slice 19 (live, after Z5 and X12-4; targeted audit, all statements scored): n 931: C 90.0 % / W 1.07 % (10) / V 8.9 %; false removals 5 of 96; 187 s, citations file and range 100 %, with range 86.3 %, names 92.2 %.
4. Points: replace the closing claim of point 13 (developer track closed on the Z4 replay estimate). New points:
   - The Z4 replay estimate (W about 0.5 %, 1 false removal) did not hold live: slice18 1.04 %, slice19 1.07 %. A replay on recorded pre-check pages does not predict a new run, because the model writes differently each run.
   - Slice19 detail: the 10 W sites (item A ×4: session persistence "private to core/auth" / "only through public.py", in a table cell, two prose sites and an index label; 6 paraphrase sites: `create_task_in_uow` "reconciles goals" ×2, "17 endpoints" over an 18-row table, `onClick`/`onConfirm` swapped, deletion worker storing SHA-256 digests, `lock_account_admission` timing). Without item A: 0.64 %.
   - False removals 5: tidy removes a whole paragraph ending in bare "Sources:" after a label strip (#24, #25: overview Purpose left empty); chain after "Those checks …" (#40, the #41 shape); identifier check misreads `id=tasks` (#9); file-attribution ignores "re-exports" (#55).
   - Broken text left: 2 dangling fragments, 1 orphan list intro, an empty section, plain-text cite lists dropped instead of converted, 3 uncited paragraphs, tail cuts on 3 of 15 pages.
   - Closing of the developer track, honest: it does **not** close. All three bars (W under 1 %, false removals at most 2, no broken-text class) are missed on the last live run. Accuracy C rose to 90.0 % and V fell to 8.9 %. The experiment stops at round 15 by the owner's schedule **(author's call)**; the residuals below are open for the builder.
5. Residuals as open points (if GA has an open-points table, append there with new ids; if not, add a short numbered "Open after round 15" list in A.4 and say so in the change note): (1) item A every run — exclusive check misses trailing clauses, "only through the public facade", table cells, index labels; (2) counts contradicting the page's own table; (3) model misattribution with no reliable rule — needs human review or a stronger model/prompt; (4) removal false positives: tidy whole paragraph, chain after "Those/These <noun>", `name=value` identifiers, "re-exports"; (5) removals leave fragments/orphan intros/empty sections with no repair; (6) plain-text Sources lists dropped, not converted; (7) tail cuts lose content (3 of 15 pages); (8) V near 9 %: run/context meta, "AI-proposed" wording, near-duplicates, "relations" for plain foreign keys.
6. Change note 1.5 entry: round 15, X12-4, Z5, slice18 and slice19 audits, new check numbers, AC range, the developer track not closed.

## Report
Write `spec-update-round15-ga-report.md` in this folder: checks added, AC range used, unverified marks added/removed, header version. Reply only with status and the AC range.
