# OW5 report — branch achl/ow5

Status: DONE_WITH_CONCERNS. Commit: see `git log achl/ow5` (single feat commit on top of 8926cbf).

## What changed
- checks.mjs: `legal.pinpoint_inputs`, `web.load`, `code.tests_workspace`; `runNodeTests` extracted from code.tests (same preload/TAP/permission rules, discovery mode when no file list; zero tests -> `CODE_NO_TESTS`); `webShim` gained `document.addEventListener` (DOMContentLoaded/load queue + `__ready`); new `webLoadShim` (inert console, queued timers, `window`) evaluated inside the same null-proto, codeGeneration-off vm context; web.load child runs under `--permission`. Exec order: web.load rank 1, code.tests_workspace rank 2.
- legal: memo.json citations vs files under `in/`; `source` required when >1 input; clause `Clause <x>` must be in that input; quote >=12 chars verbatim after whitespace normalization; no citations/no input = fail. Page number not resolved (ponytail comment).
- web.load: static rejects of network/external refs (scheme or `//`, not data:), meta refresh, missing ids referenced by getElementById in scripts and inline handlers; local `<script src>` inlined; scripts + ready handlers + timers drained once; any uncaught error/timeout = fail. fetch/XHR do not exist in the context.
- TS: `Template.userChecks?`, templates.json userChecks for the 3 families, oneshot `requiredChecks = userChecks ?? filtered`, CHECK_CODES +3 (orders 8-10: LEGAL_SOURCE, WEB_ACTION, CODE_REGRESSION). boundary stays fixture-only; skipped fixture checks remain `NOT_CHECKED:*`.

## Tests
- checks.test.mjs 31/31 (9 new: pass/fail/hostile per check incl. 5 escape probes guarded and unguarded, exit(0)/skip-only, no tests, order).
- sample-code: `npx vitest run` 713/713, `npx tsc --noEmit` clean. Added: checker.test.ts (3 checks x pass/fail/unavailable/missing), oneshot.test.ts (3 families reach verified; failed web.load not verified), fixtures.test.ts counts.
- learner/web/rust not touched; docker not run.

## Concerns
- templates.json revision left at 1 and seed uses INSERT OR IGNORE: an existing DB seeded before this change keeps old templates (no userChecks) -> those families stay `incomplete` (fail-closed) until reseeded. Bumping revision would change cell identity; not done.
- Mechanical-only: a workspace test suite can be trivially self-passing (minTests 1); web.load does not verify behaviour; legal does not resolve page numbers. UI-02 wording unchanged.
- Checker image must ship the new checks.mjs (Dockerfile.checker copies it; not rebuilt here).

## Fix round 1 (Ruling OW5 r1)
Status: DONE_WITH_CONCERNS. Files: `checks.mjs`, `checks.test.mjs`, `sample-code/app/achl/{oneshot,checker,projector,fixtures}.ts`, tests.

- **I-1 FIXED.** `OneShot.restageInputs()` (used by `check()`): drops every `in/**` entry from the snapshot tar and re-adds `plan.inputs` under `in/` before the checker sees it (so agent edits/deletes/extra `in/` files never arrive). Inputs now provisioned mode 444 (was 600). Fixture inputs (root paths) untouched. Tests: oneshot "checker only ever sees the original inputs".
- **I-2 + automated MEDIUM FIXED.** Mapping chosen: user inputs = `in/**`; deliverable tree = everything outside `in/`. The user's ORIGINAL test files (inputs matching node's test-name patterns, not in node_modules) are laid over a temp copy of the deliverable tree at their `in/`-stripped path and run there by explicit file list (so `in/calc.test.mjs` importing `./src/calc.mjs` exercises the agent's `src/calc.mjs`; non-test inputs are NOT copied, so unpatched `in/` code cannot pass). Agent-added tests never run, so cannot count toward minTests. A deliverable file at a user test's path with different bytes = CODE_REGRESSION; no user test files = fail with `CODE_NO_TESTS`. `evaluate()` maps a `CODE_NO_TESTS` fail to verdict `unavailable` + code `CODE_NO_TESTS` (incomplete; a real failure still wins, other unavailability gives CHECK_UNAVAILABLE); added to EXCLUDED_CODES. Modified/deleted `in/` tests are covered by I-1 re-staging. Tests: 4 checks.mjs tests (C4, agent-added, modified copy, no-tests), checker.test.ts.
- **I-3 FIXED.** web.load child: `unhandledRejection`/`uncaughtException` => fail; verdict after two `setImmediate`s so promise jobs drain; microtask loop killed by parent timeout => fail. Timer queue not empty after 1000 callbacks => throws => fail (M-9). Tests: rejected promise, async throw, microtask loop, self-requeueing timer, unhandled reject() fail; honest async passes.
- **I-4 FIXED.** `webShim(list, wide)`: web.load only (web.action unchanged). Inert closure-held surface: window/document `addEventListener` (load/DOMContentLoaded queue), `querySelector('#id')` (null if missing, inert element for other selectors), `querySelectorAll`, `createElement*`, `body/head/documentElement`, `readyState` complete, `title`, element `onclick/innerHTML/value/...` accessors (strict-mode safe), `style`, `dataset`, `classList`, `setAttribute`, `appendChild`, etc.; `requestAnimationFrame`, `matchMedia`, `getComputedStyle`; unquoted `id=x` parsed. Hardening kept (null-proto ctx, codeGeneration off, frozen protos, primitives only, `--permission`); existing 5-probe escape tests still pass. Test: honest real-world page passes, missing `#id` still fails.
- **Minors FIXED:** script inliner now linear single pass (60k `<script ` tags test < 5 s) with total inlined cap = MAX_FILE_BYTES; per-check try/catch => that check `unavailable`, others run (test with throwing template getter); legal clause cap 64 + generic `detail` strings (no user text), 800 KB clause = normal LEGAL_SOURCE fail; suite `ok` lines no longer count: pass = reporter `# pass` (test incl. describe+it.skip); CODE_NO_TESTS distinct (above); seeding upserts `userChecks` only via `ON CONFLICT(scope,id,revision) DO UPDATE ... json_set` (json_remove if absent), requiredChecks/revision/cell identity unchanged (fixtures.test.ts); oneshot failed-check test now asserts `incomplete` + `WEB_ACTION` (M-8).
- **Deferred (per ruling):** network-scan forms (M-1), quote↔clause tie (M-4), oversize unrelated input (M-6), weak oneshot assertion beyond the above.

Commands: `node --test rust-lightweight-agent/benchmarks/achl/checks.test.mjs` 38/38; `cd sample-code && npx vitest run` 717/717 (34 files); `npx tsc --noEmit` clean. No docker.
Concerns: (1) the user-run contract must tell the agent to write patched files OUTSIDE `in/` (prompt text not changed here); (2) minTests 1 with user tests only — a user test file that is itself trivial still passes; (3) checker image must be rebuilt with new checks.mjs.

## Fix round 2 (Ruling OW5 r2)
Status: DONE. Files: `checks.mjs`, `checks.test.mjs`, `sample-code/app/achl/oneshot.ts`, `tests/achl/oneshot.test.ts`. Seed catalog fragments untouched (digests unchanged).
- **N-1 FIXED.** `RUN_CONTRACT` line appended to the user-run message when inputs exist (oneshot.ts). `checkCodeTestsWorkspace` layers: non-test inputs (in/-stripped) -> deliverable -> protected originals (user tests + in/ files under test/, tests/, __tests__/, fixtures/, __fixtures__/); requires >=1 non-test deliverable file outside in/. Tests: honest agent writes only `calc.mjs`, user test imports unchanged sibling `util.mjs` -> pass; nothing delivered -> fail.
- **N-2 FIXED.** `restageInputs` only when `plan.session` (user runs). Test: fixture run keeps agent-added `in/extra.txt`.
- **N-3 + automated #1 FIXED.** Deliverable altering/shadowing a protected file, or a file/dir path conflict with a user test or staged input, or any copy error -> `fail` CODE_REGRESSION (not unavailable). Restage also drops exact key `in`. Tests: dir at `calc.test.mjs/x` -> fail; `in` as a file -> checker sees originals only; helper under `tests/` changed -> fail, identical copy ok.
- **Automated #2 FIXED** via the layered overlay (agent edits of in/tests helper are restaged away in oneshot and rejected if shadowed outside in/).
- **Automated #3 FIXED.** `runNodeTests(..., countFiles)` adds a junit reporter and counts only passing testcases whose `file` is one of the user test files. Test: a module registering 3 tests does not satisfy minTests 2 (minTests 1 passes).
- **N-4 FIXED.** Inlined local script count capped at 256 -> fail. Test: 300 scripts fail fast.
- **N-6 FIXED.** Element `querySelector` -> inert element; `getElementsByClassName/TagName/Name` (element+document); `parentElement` null; `style.setProperty/removeProperty/getPropertyValue`; frozen `localStorage`/`sessionStorage` stubs; `?query/#hash` stripped from local src; unquoted `src=a.js` inlined (runs, so a failing script fails). Test added. JSON-LD `<script type>` still run as JS (pre-existing, not in ruling).
- **N-5 deferred.**
Commands: `node --test checks.test.mjs` 43/43; `cd sample-code && npx vitest run` 719/719 (34 files); `npx tsc --noEmit` clean. No docker.
Residual: junit `file` attribution is forgeable by in-process code (same accepted OW1 residual).

## Fix round 3
- N-7: junit testcase parse now reads `name="value"` attribute pairs (handles unescaped `>` in names, self-closing and open tags), `&amp;` decoded last. Tests: `=>` / `>` names count.
- N-8: "Unchanged inputs need not be copied." appended only when requiredChecks includes `code.tests_workspace`; positive/negative assertions in oneshot.test.ts.
- N-6: web.load `parentElement` returns an inert element; test added.
- Verify: checks.test.mjs 45/45; tsc clean; vitest 34 files / 719 tests pass.
