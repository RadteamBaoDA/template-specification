# OW5 re-review r1 (81f3a87..8a7542e, fix commit 8a7542e)

Read-only. Probes in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/ow5-rereview/` (`h.mjs`, `code.mjs`, `web.mjs`, `m.mjs`, `m2.mjs`) import the worktree `checks.mjs` via `runPublicChecks`; Node v24, Windows. The test suites were not re-run. The report claims checks 38/38, vitest 717/717 and tsc clean, and names the covering tests. The diff matches those claims.
Paths: `checks.mjs` = `.worktrees/achl-ow5/rust-lightweight-agent/benchmarks/achl/checks.mjs`; `oneshot.ts` etc. = `.worktrees/achl-ow5/sample-code/app/achl/...`.

## Finding verdicts

- **I-1: legal.pinpoint_inputs trusts agent-written `in/` files.** ADDRESSED.
  - `oneshot.ts:788-793` `restageInputs` drops every `in/*` key and re-adds `plan.inputs`. `check()` (`:795-798`) uses it on both the first check and the repair check.
  - Inputs are provisioned with mode 444 (`:860`).
  - The oneshot test proves that edits, extra files and the tampered `in/ledger.csv` never reach the checker.
  - Input names are `sanitizeName` basenames (`files.ts:66`), so `in/` names cannot carry traversal.
  - See N-2 and N-3 for side effects.
- **I-2: code.tests_workspace runs the unpatched `in/` tests.** ADDRESSED as a defect.
  - `checks.mjs:1147-1180` runs only the original `in/` test files, laid over a temp copy of the files outside `in/`, using an explicit file list.
  - C4 (nothing delivered) → fail. Agent-added tests are not run. A modified copy at the same path → CODE_REGRESSION (`:1170`). No user tests → CODE_NO_TESTS.
  - Probes R1 (honest patch at root) → pass. R2 (in-place edit only) and C4 → fail.
  - Fitness gap: N-1.
- **I-3: web.load misses async errors.** ADDRESSED.
  - `checks.mjs:237-238` installs the rejection/exception hooks. The verdict waits two immediates (`:272`).
  - Re-probed: the rejected promise, async throw and microtask loop all fail. The microtask loop is killed by the parent timeout after 2.5 s (D1).
  - A late-rejection handler that is attached within the same drain correctly passes (D6).
  - Residual: N-5.
- **I-4: the shim is too narrow, so honest pages fail closed.** ADDRESSED for the ruling's list.
  - Added: window/document `addEventListener`, `querySelector('#id')`/`querySelectorAll`, `createElement*`, `appendChild`, `classList`, `setAttribute`, strict-mode-safe `on*` accessors, and unquoted ids (`checks.mjs:46-137`, `:256`).
  - Family-shaped pages pass: F1 (getElementById + click → status) and F2 (inline onclick). F14 (arrow functions + listener options) also passes.
  - Residual fitness: N-6.
- **M-2: the inliner is quadratic and inline amplification is uncapped.** ADDRESSED.
  - `inlineLocalScripts` (`checks.mjs:1109-1137`) is linear.
  - 2 MB of `<script ` → fail at the child timeout, with the parent not stuck (W13').
  - 200 × 1.9 MB → fail after 8 ms (byte cap at `:1130`).
  - Residual (count, not bytes): N-4.
- **M-3: any throw aborts the runner.** ADDRESSED.
  - Each check is wrapped in try/catch (`:1278-1291`).
  - The clause is capped at 64 characters (`:1099`). An 800 KB clause → LEGAL_SOURCE after 3 ms.
  - `detail` strings no longer carry user text.
  - Residual: a throw that the agent can trigger maps to `unavailable`, not to the family code (N-3).
- **M-5: a suite `ok` line counts as a passed test.** ADDRESSED.
  - `passed = summary.pass` (`:1052`).
  - describe + `it.skip`, and describe + `it.todo`, both → fail (pass=0).
- **M-7: CODE_NO_TESTS is not distinct.** ADDRESSED.
  - `checker.ts:116-137`: no tests → `unavailable` with code `CODE_NO_TESTS`. A real failure still wins.
  - `projector.ts:14` puts it in EXCLUDED.
  - It is user-determined (inputs are re-staged), so the agent cannot steer it.
  - `rollout.ts:158` does not count it in `missing`. That is correct.
- **M-8: the oneshot failure test is weak.** ADDRESSED. The test now asserts `incomplete` + `WEB_ACTION` (`oneshot.test.ts`). It still does not drive the real checks.mjs through the runner, which is deferred.
- **M-9: "run to idle" is capped, not reached.** ADDRESSED.
  - `checks.mjs:219-224` throws when there are more than 1000 callbacks. W5b → fail, while 999 honest timers → pass.
  - Cost: a `requestAnimationFrame` or poll loop now fails (F7). This is acceptable for the button/status family.
- **Seeding upsert of userChecks.** ADDRESSED.
  - `fixtures.ts:265-271` uses `ON CONFLICT … json_set/json_remove` on `$.userChecks` only.
  - The test proves that requiredChecks and revision stay unchanged.
- **Automated HIGH (mutable `in/` inputs).** ADDRESSED by the I-1 re-staging, which the ruling chose over the digest approach.
- **Automated MEDIUM (self-attested tests).** ADDRESSED: only the user's original test files run.
  - The accepted OW1 residual stands: in-process gaming. R7: a deliverable module imported by the user test forges the TAP destination and exits → pass.
  - The trivial user test residual also stands, as ruled.
- **M-1, M-4, M-6:** DEFERRED per Ruling OW5 r1. Not verdicted.

## New breakage / residuals in the fix diff

- **N-1 (Important, e2e fitness): an honest workbuddy_code agent fails user runs.**
  - Why it fails:
    - The seed prompt says "Edit only that file", and the skill says "Do not add, delete or rewrite any other file" (`achl-seed/catalog/workbuddy_code/*`).
    - The user-run message lists only `/workspace/in/<name>` (`oneshot.ts:357-360`).
    - Inputs are now 444, and edits under `in/` are discarded.
  - So an agent that follows instructions either cannot edit, or edits in place → CODE_REGRESSION (R2).
  - Even an agent that writes the patched file at `/workspace/<name>` fails whenever the test imports an unchanged sibling input, because non-test inputs are not overlaid (R3).
  - These count as quality failures, which skews learning.
  - Smallest fix, with cell, revision and release digests unchanged:
    - (a) `oneshot.ts` userRun `message`: when `inputs.length`, append one fixed line. Suggested text: "Files under /workspace/in/ are read-only originals. Write every output under /workspace/ outside in/; a changed input goes to /workspace/<same name> (this counts as editing that file)." The message is per-run and not part of cell identity or the release digest. Editing the seed fragments would change catalog sha256 and the release digests, so do not.
    - (b) `checks.mjs:1163-1173`: lay the non-test inputs down first (in/-stripped), then the deliverable over them, then the original tests. Keep C4 failing by requiring at least one non-test deliverable file outside `in/`.
  - With (b), the agent writes only the changed file. Without (b), the line in (a) must also say "copy unchanged input modules your tests import".
- **N-2 (Minor): re-staging also runs on fixture runs.**
  - `restageInputs` deletes snapshot `in/*` for fixture runs too. Their `plan.inputs` are root paths, so nothing is re-added.
  - Files the agent adds under `in/` become invisible to `code.boundary` and to any "extra file" check, so a boundary violation passes.
  - The agent gains nothing toward the tests.
  - Fix: restage only on user runs (`plan.session`/origin). Do not use "has `in/` inputs" as the condition: that would re-open I-1 for user runs with zero inputs.
- **N-3 (Minor): a throw the agent can trigger → `unavailable` (excluded), not a failure.**
  - R4: a deliverable directory at a user test's path (`calc.test.mjs/x`) → EISDIR in `put` → the runner catch → `unavailable` → CHECK_UNAVAILABLE.
  - Partly countered: `rollout.ts:57/158` rolls back a candidate whose missing-check rate rises.
  - Fix: wrap the copy in `checkCodeTestsWorkspace` → `fail("deliverable conflicts with a user test path")`.
  - Same class: re-staging when the agent replaced the `in/` directory with a file named `in`. `restageInputs` keeps key `in` and adds `in/x`, so `extractTar` (`deploy/checker/run-checks.mjs:92-93`) throws and every check becomes unavailable. This needs `rm` of the directory (no bash in toolCeiling). One-line fix: also drop the key `in` exactly.
- **N-4 (Minor): parent-side cost from the inline count.**
  - A 2 MB entry of `<script src="a.js"></script>` (≈75k tags, empty `a.js`) takes 14 s of parent time: about 75k × (safeResolve + lstat + read).
  - That is under the 30 s runner timeout but close to half of it on Windows.
  - Fix: cap the number of inlined scripts (e.g. ≤256) → fail.
- **N-5 (Minor): the settle pass is shallow.**
  - Timers or load listeners registered from a promise job after `__idle()`/`__ready()` never run, so their errors are unseen (D4, D5).
  - The same holds for `Atomics.waitAsync` (D7).
  - Hostile value is nil, since an empty page already passes. It is only an under-detection for honest async init. Optional: run `__idle()` again inside the first `setImmediate`.
- **N-6 (Minor, fitness): honest pages that still fail closed.**
  - Element-level `querySelector` returns `null`: `nul` at `checks.mjs:84`. Meanwhile `document.querySelector('.x')` returns an inert element, which is inconsistent (F3).
  - Also failing: `localStorage` (F4), `style.setProperty` (F5), `getElementsByClassName/TagName` (F6), `parentElement` (F10), and `<script src="a.js?v=1">` (F12).
  - Unquoted `<script src=a.js>` is silently not inlined (F11): the page passes without its script having run.
  - Pre-existing: `<script type="application/ld+json">` is run as JS → fail (F9).
  - Cheapest: make element `querySelector` return `inert()`, add `parentElement: inert`, add `getElementsBy*: none`, add `style.setProperty: noop`, and add an inert `localStorage`/`sessionStorage`. Strip `?…#…` from a local src. Skip `<script>` whose type is not JS.

No Critical. The only new Important is N-1, an e2e fitness gap rather than a security hole.

## Hostile re-probes (results)

| Probe | Result | Expected |
|---|---|---|
| E1–E7 realm escape via new stubs (`body/style/classList/matchMedia/getComputedStyle` → `.constructor.constructor`, `Error.prepareStackTrace`, title-setter function round-trip) | no `pwn`, page passes (guarded) | no escape ✔ |
| D1 microtask loop | fail, 2.5 s | fail ✔ |
| D2 `for(;;) createElement` / D3 300k inert elements | fail, ~1 s (timeout) | fail ✔ |
| D4/D5 late timer / load listener from a microtask that throws | pass | N-5 |
| W13' 2 MB `<script ` | fail, 2.5 s | ✔ (linear) |
| W14' 200×1.9 MB inline | fail, 8 ms | ✔ |
| W14''' 75k empty inlines | fail, 14 s | N-4 |
| R1 honest patch at root | pass | ✔ |
| R2 in-place edit only / C4 | fail | ✔ (but see N-1) |
| R3 test imports unchanged sibling input | fail | N-1 |
| R4 deliverable directory at user test path | **unavailable** | N-3 |
| R5 deliverable `package.json` type flip | fail | ✔ |
| R6 `node_modules/assert` shadow (bare `assert`) | fail (core wins) | ✔ |
| R7 deliverable forges TAP and exits | pass | accepted OW1 residual |
| R8 modified copy of the user test elsewhere | not run | ✔ |
| R10 50 MB deliverable file | pass, 94 ms (copied uncapped) | ok; tar limits upstream |
| R11 agent `.cjs` test | not run | ✔ |
| R12 one trivial plus one real user test, broken code | fail | ✔ |
| M5/M5b describe + skip/todo | fail | ✔ |
| M9 self-requeue / 999 honest timers | fail / pass | ✔ |
| L13' 800 KB clause | LEGAL_SOURCE, 3 ms | ✔ |

Symlinks and hardlinks were not creatable here (Windows EPERM, as in r0). In this code path `walkSnapshotFiles` rejects symlinks → fail "snapshot rejected", and `readTar`/`extractTar` refuse link entries upstream.

## Out-of-scope observations

- The user-run task message and the repair prompt carry only `code.tests_workspace: CODE_REGRESSION`. Together with N-1 this gives the agent no path to recover.
- `checkCodeTestsWorkspace` copies the whole snapshot with no per-file size cap. This is bounded only by upstream tar limits.

## Verdict

**Fix round:** All findings addressed (I-1..I-4, the in-scope minors, and both automated findings). No new Critical. One new Important is open: **N-1**, the user-run contract gap that makes honest workbuddy_code agents fail. Minors N-2..N-6 are recommended. Smallest N-1 fix: (a) a fixed run-contract line in the userRun `message`, plus (b) laying the non-test inputs under the deliverable in `checkCodeTestsWorkspace`. Neither touches the seed fragments, so the cell and the digests are unchanged.
