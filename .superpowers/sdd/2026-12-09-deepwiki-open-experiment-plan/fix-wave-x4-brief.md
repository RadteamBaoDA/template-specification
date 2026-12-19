# Fix wave X4 — functional wiki: losses and presentation defects of audit round 7

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-x3-report.md` (the wave just before you, same files), then the audit `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round7.md` sections Step 1 (rows "Loss", "New V", R1, 37), Step 2b, Step 5. Same scope, bans and gates as `fix-wave-x3-brief.md` (read its Scope paragraph); tests in `test_und_fixwave_x4.py`; each item: test first, see it fail.

## IN
1. Lost facts:
   a. Checkbox disabled condition (task-list `disabled={...}` on a checkbox control): X2 reads `disabled` for buttons; extend to every control kind, incl. controls rendered in a list item (`.map(...)`).
   b. Shown text: when the client handler of the use case's call shows one text for every error (a single `onError`/`catch` with one text and no status test), that text is the Shown cell of EVERY exception row of the use case (mark task: `task.updateFailed`).
   c. Update-goal 409 Shown empty: the client tests the status / error code in the form component that calls the update; bind it (X2 rule E) — find why X2 left it empty and fix the binding generally.
2. Humanising (by code, no model):
   a. Enabled/Disabled cells: render the expression in words: `!x` -> "x is not set", `!!x` / `x` -> "x is set", `a || b` -> "a or b", `a && b` -> "a and b", `x.isPending` / `isPending` -> "x is in progress" (owner name humanised), `!ready` -> "not ready"; identifiers humanised (camelCase/snake_case -> words). Anything else: keep the code in a code span.
   b. Placeholders `{title}`, `{state}`, `{revision}`, `{expected_revision}`, `{task.revision}` in labels/results -> `<title>` style words ("the task title", "the revision") — rule: a `{name}` placeholder becomes "<humanised last segment>" in angle-free words: "{title}" -> "(title)". Pick one style, apply everywhere, test.
   c. Raw names in Field Limits / steps / rules (`key`, `position`, `next`, `expectedrevision`, `stale_revision state`, `DueInstantOffsetRequired`, `Userinfo sub`): humanise identifiers (split camel/snake, lower case) and never glue words ("expectedrevision" is a bug: find where words are joined without a space). A CamelCase constant shown as a rule statement is replaced by its humanised form.
   d. A constant/config name (UPPER_SNAKE) is never an entity on a page (`SESSION_COOKIE` as entity on UC-GOO-01).
   e. Combined entity labels "A , B": one node per entity in maps; text lists use "A and B".
   f. Template sentences "verifies cookie, submitted.", "verifies userinfo": a check step over several subjects is "The system checks <humanised subject 1> and <subject 2>."; duplicates in one step removed.
   g. "the step fails (6 checks)" -> "any of the 6 checks of this step fails" (template).
   h. ".;" -> ";" (punctuation joiner bug).
   i. Truncated labels ("Action refresh current go…"): never cut a label inside a word; cut at a word boundary with "…" or not at all when <= 60 chars.
3. Duplicates: Field Limits rows unique by (entity, field, limit); entity nodes unique in a diagram; rule catalogue: two rules with the same normalised statement and the same target are one rule (keep the lower id; references to the other id are redirected).
4. Empty cells: the Goal cell of a use case in the feature UC table is never empty: fall back to the template goal; the tests-page cells listed in Step 5 must have content or the row is not written.
5. Template goal sentences "The system creates Goal." / "The system updates Goal.": when the use case has a UI trigger label, the goal is "<Actor> <label in lower case> (<entity>)"; else keep.

## Done when
Same gates as X3 (suite passes with baseline = X3's count, v1 diff empty, no_html count 1). Offline replay: for each Step 5 defect line and each Loss/New V row: FIXED / NOT with the new text.

Write `fix-wave-x4-report.md` EARLY and update after each item. Return only: status, one-line test summary, concerns.
