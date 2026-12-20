# OW5 — user-side mandatory checks (owner point 6). Worktree `.worktrees/achl-ow5`, branch `achl/ow5` (cut after OW1 merged).

Problem: `achl-seed/templates.json` requiredChecks per family: lab_legal ["legal.pinpoint"], workbuddy_web ["web.action"],
workbuddy_code ["code.boundary","code.tests"]. `app/achl/oneshot.ts` VALUE_CHECKS drops checks that compare against fixture
expected values for user runs (I4) → these three families have zero mandatory checks on a user run → always
`incomplete` (CHECK_UNAVAILABLE). Office/professional keep at least one check.

Fix (best solution, decided): add user-side check variants that need only the run's own inputs/outputs, implemented in
`rust-lightweight-agent/benchmarks/achl/checks.mjs` next to the existing ones (same JSON result contract, same safety
layers OW1 added — per-file nested-subtest TAP rule, in-context DOM, permission-model child, executing checks last):
- `legal.pinpoint_inputs` (lab_legal): every pinpoint citation in the deliverable resolves to an attached input file and
  location, and every quoted span appears verbatim (whitespace-normalized) in that input. No citations at all = fail.
- `web.load` (workbuddy_web): the delivered page parses, its scripts run to idle without an uncaught error inside the
  hardened context, makes no network request, and every element referenced by an inline handler/`getElementById` in its
  own scripts exists. No expected click outcome needed.
- `code.tests_workspace` (workbuddy_code): runs the workspace's own test suite (node --test discovery) under the
  OW1 rules with `minTests` 1; no tests found = fail (distinct code). `code.boundary` stays fixture-only.
Templates gain `userChecks` (array) in templates.json + the TS template type; for a user run `requiredChecks` =
`template.userChecks ?? requiredChecks.filter(not VALUE_CHECKS)`; skipped fixture checks stay listed as limitations
(NOT_CHECKED). Fixture/eval runs are unchanged. Add CHECK_CODES mapping, checker.test.ts cases and checks.mjs node tests
(pass + fail + hostile case each), and an oneshot test proving a user run of each of the 3 families can reach `verified`.
UI-02 copy: mechanical checks never claim legal/business correctness — keep that wording.
