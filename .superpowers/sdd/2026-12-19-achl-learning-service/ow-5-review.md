# OW5 review: user-side mandatory checks (cf0b9d0..81f3a87, feat commit be88c44)

The reviewer worked read-only. Probes ran from `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/ow5-review/` (`legal.mjs`, `web.mjs`, `web2.mjs`, `code.mjs`, `redos.mjs`, harness `h.mjs`). They import the worktree's `checks.mjs` and run on Node v24.14.0 under Windows. Re-ran: `node --test checks.test.mjs` 31/31, and `npx vitest run` on oneshot/checker/fixtures 92/92.
Paths: `checks.mjs` = `.worktrees/achl-ow5/rust-lightweight-agent/benchmarks/achl/checks.mjs`; `sample-code/...` = `.worktrees/achl-ow5/sample-code/...`.

## Verdicts

- **Spec compliance: ❌**
  - The brief says a citation must resolve to an **attached** input. The check accepts any `in/` file found in the snapshot (I-1).
  - The brief says the page must run **to idle without an uncaught error**. Errors in promise jobs are never observed (I-3).
  - code.tests_workspace runs the user's unpatched `in/` tests, so its verdict does not depend on the deliverable (I-2).
  - These hold and are fine: the user run maps `userChecks`, fixture runs are unchanged, AR-1 is clean, and the UI-02 wording is unchanged.
- **Quality: ❌ (all fixable).** The code is small and reuses the OW1 layers: null-proto context, code generation off, `--permission` child, the TAP preload/reporter rule, and running executing checks last. No realm escape was found. Problems:
  - The web.load shim is so narrow that most honest real-model pages fail closed (I-4).
  - Two parent-side DoS shapes exist, and any throw inside a check aborts the whole runner (M-2, M-3).

Counts: **Critical 0 · Important 4 · Minor 9**

## Important

**I-1: legal.pinpoint_inputs trusts any `in/` file in the snapshot, so fabricated citations pass.**
- Where: `checks.mjs:1011-1013` (every `in/*` file is an "input") and `:1022-1027` (source lookup).
- Inputs are staged with mode 600 (`sample-code/app/achl/oneshot.ts:852`), and the checker gets the agent's whole `/workspace` snapshot. An agent can:
  - write `in/notes.txt` holding "Clause 9 … invented text" and cite it (probe L1 → **pass**);
  - append a fake clause to the single real input (L1b → **pass**).
- Hallucinated citations are exactly what this check exists to catch. FR-RST-06 requires "the original preserved outside sandbox writes".
- Fix (trusted side, smallest): in `OneShot.check()` (`oneshot.ts:787-795`), build the checker tar as the snapshot files minus every `in/**` entry, plus the original `plan.inputs`. Also stage the inputs read-only (444).
- Test: an agent-written `in/x.txt` or an edited input → `LEGAL_SOURCE`.

**I-2: code.tests_workspace discovers the user's unpatched `in/` tests.**
- Where: `checks.mjs:1143` → `runNodeTests(snapshotDir, [] …)` → `node --test` discovery over the whole snapshot, including `in/`.
- Probe C4: a workspace holding only `in/add.mjs` and `in/add.test.mjs`, with no deliverable, gets **pass**, so the run is verified with no agent work.
- The reverse also happens. In a bug-fix task the user's in/ tests fail on in/ code that the agent did not patch (`deliverUser` skips `in/`, `oneshot.ts:395`), so a correct patch outside `in/` still fails.
- Fix:
  - Build the file list in checks.mjs with `walkSnapshotFiles` (this also rejects symlinks). Keep node's default test-name patterns (`*.test.*`, `*-test.*`, `*_test.*`, `test-*.*`, `test.*`, `test/**`), excluding `in/**` and `node_modules/**`. Pass the list explicitly. An empty list → `CODE_NO_TESTS`.
  - State in the user-run contract that patched files are written outside `in/`. This pairs with re-staging the originals (I-1).
- Residual per the brief ruling: with minTests 1, a trivial agent-written test makes broken code pass (C3, also C20 / M-5). Because user-run outcomes feed learning (FR-RUN-03 projection), the owner should confirm that this reward-hackable verified state is acceptable. The alternative is to require that a test file supplied in the inputs is run unchanged.

**I-3: web.load never sees asynchronous errors.**
- Where: `checks.mjs:189-200`. The child calls `done(true)` → `process.exit(0)` synchronously after `__idle()`, so promise jobs queued by the page never run.
- Probes, all **pass**:
  - W3 `Promise.resolve().then(()=>{throw})`;
  - W3b an `async` function that throws after `await`;
  - W3c an infinite loop inside a microtask.
- Fix:
  - Add `process.on("unhandledRejection", () => done(false, "unhandled rejection during load"))`.
  - Replace the final `done(true, …)` with `setImmediate(() => done(true, …))` so microtasks drain first. A microtask loop then runs into the 2.5 s parent timeout and fails.
  - Optionally, `microtaskMode: "afterEvaluate"` on the context makes the per-call 1 s timeout cover microtasks too.
- Add W3/W3b/W3c as hostile tests.

**I-4: the web.load shim makes ordinary honest pages fail closed.** This is a fitness problem for real e2e runs, not a security hole.
- The shim exposes only `getElementById`, element `id`/`textContent`/`addEventListener('click')`, and `document.addEventListener` (`checks.mjs:28-83`, `:139-157`). Elements are frozen.
- These honest pages all fail with WEB_ACTION:
  - W1 `window.addEventListener("load")` (window = globalThis, which has no addEventListener);
  - W2 `querySelector`;
  - W2b `el.onclick =` in strict mode;
  - W2c `createElement`/`appendChild`;
  - W2d `classList`;
  - unquoted `id=x` attributes referenced from script (the regex at `:175` only reads quoted ids).
- Real model deliverables use these APIs routinely. workbuddy_web user runs will mostly fail, and the repair prompt carries only `web.load: WEB_ACTION`.
- Fix: add inert stubs in `webLoadShim`. The check only claims "no uncaught error", so stubs do not weaken it.
  - `window.addEventListener` feeds the same ready queue.
  - `querySelector('#id')` returns the element or null, and `querySelectorAll` returns `[]`.
  - `createElement` returns an inert frozen element.
  - Elements accept `onclick`/`innerHTML`/`style`/`classList`/`setAttribute`/`appendChild` as no-ops.
  - Accept unquoted ids.
- Add an "honest real-world page" test.

## Minor

- **M-1: the "no network request" claim covers less than it says** (`checks.mjs:170`).
  - These pass: `<img srcset>` (W7), CSS `url()` (W7b), `<base href>` (W7c), SVG `<image href>` (W7d), `window.location=` (W7e), `<input type=image src>` (W7g), and `import("https://…")` (W12f).
  - Fix: scan `src|srcset|href|action|formaction|data|poster|ping|background` on any tag, plus `url(` and `import(` with a scheme or `//`. Or narrow the wording of the limitation.
- **M-2: parent-side DoS in the `<script src>` inliner** (`checks.mjs:1051-1056`). This code runs outside the child timeout.
  - The regex is quadratic on repeated `<script ` with no `>`: 320 KB took 1.7 s, so a 2 MB entry ≈ 70 s, past the 30 s runner timeout, and the whole result becomes unavailable (W13).
  - Each `<script src="a.js">` re-inlines the file with no total cap: 200 × 1.9 MB = 380 MB was inlined, sent to the child, and **passed** (W14).
  - Fix: bound the attribute run (`[^>]{0,2048}`) or tokenize linearly. Fail when the total inlined bytes exceed `MAX_FILE_BYTES`.
- **M-3: any throw inside a check aborts `runPublicChecks`.**
  - L13: a 800 KB clause → `new RegExp` throws "Regular expression too large" (`checks.mjs:1032`). The runner exits, and every check becomes `unavailable` → CHECK_UNAVAILABLE, not LEGAL_SOURCE. The agent's failure then reads as an infrastructure gap.
  - Fix: wrap each `switch` case (`:1109-1151`) in try/catch → `fail` with the family code. Cap the clause length (≤64) and the size of `detail`.
- **M-4: the quote is not tied to the cited clause.** L4 (a quote from Clause 2 cited as Clause 1) and L5c (a quote spanning two clauses) pass. Fix: look for the quote only between the matched `Clause <x>` and the next `Clause ` heading.
- **M-5: TAP counting counts `ok` lines for suites as passes** (`checks.mjs:968-972`).
  - C20: a `describe` that holds only `it.skip` → pass with minTests 1. This is pre-existing in code.tests, but cheaper to exploit now.
  - Fix: use `summary.pass >= minTests` (node's `# pass` counts tests, not suites).
- **M-6: one bad input fails the whole legal check.** An unrelated input over 2 MB fails the check even when the cited input is fine (L7, "input file unreadable"). Binary inputs are read as UTF-8 (L8). Fix: read only the inputs that are cited, and fail or mark unavailable per citation.
- **M-7: `CODE_NO_TESTS` loses its meaning.** It is "distinct" only inside the checker. `evaluate` maps it by checkId to `CODE_REGRESSION` (`sample-code/app/achl/templates.ts:26`), so the repair prompt tells the agent "regression" when no tests were found. Accept this, or add a code.
- **M-8: the oneshot failure test is weak.** "a failed user-side check fails the run" asserts only `not.toBe("verified")` (`sample-code/tests/achl/oneshot.test.ts`, new block). Assert the status and `WEB_ACTION`. No test drives the real checks.mjs through the runner on a realistic deliverable.
- **M-9: "run to idle" is capped, not reached** (`checks.mjs:155`). Self-requeueing timers pass after 1000 iterations (W5b). Fail when the cap is hit with the queue still non-empty.

## Specific questions

- **User runs and fixture runs.** Correct.
  - `oneshot.ts:340`: `userChecks ?? requiredChecks − VALUE_CHECKS`.
  - `skipped` still lists every value check as `NOT_CHECKED:*` (`:339`, `:415`).
  - Fixture runs use `fixture.requiredChecks` (`:472`), which `generateFixtures` hard-codes (`fixtures.ts:92-215`), so they are unchanged.
  - Office and professional have no `userChecks`, so the fallback keeps their old behaviour.
- **AR-1.** Clean.
  - New results cross the trust boundary as `{checkId, verdict, errorCode}` only (`deploy/checker/run-checks.mjs:225`, `app/achl/checker.ts:91-95`).
  - The receipt and result code come from `CHECK_CODES` by checkId.
  - `verdictsOf` keeps checkId and verdict only (`oneshot.ts:1025-1030`).
  - No hashes are added.
  - One observation: the new `detail` strings embed the user's file name and clause text (`checks.mjs:1032`, `:1035`). They are safe only while the strip holds, so cap or genericize them along with M-3.
- **UI-02.** Unchanged: `web/src/VerifiedRun.tsx:6` "Checks prove structure, not business or legal correctness". `detail` never reaches the UI.
- **Seeding (implementer concern).** Yes: update `userChecks` in place, and only `userChecks`.
  - Cell identity is family × `t.revision` × language × profile × image × policy (`releases.ts:654`). It does not include the body, so the cell is unchanged.
  - Bumping the revision would orphan learning history.
  - Fix in `fixtures.ts:265`: `INSERT INTO achl_template(...) VALUES (...) ON CONFLICT(scope, id, revision) DO UPDATE SET body = json_set(achl_template.body, '$.userChecks', json_extract(excluded.body, '$.userChecks'))`. Use `json_remove` when the field is absent. This leaves `requiredChecks` of a revision immutable, so fixture semantics do not drift.
  - Test: seed the old body, reseed, then check that `loadTemplate().userChecks` is set and `cellKey` is unchanged.
  - Until this lands, an old DB keeps the three families `incomplete` (fail-closed).

## Probe results (verdict = what the check returned)

| Probe | Result | Expected | |
|---|---|---|---|
| L0 honest citation | pass | pass | ok |
| L1 agent-written extra `in/notes.txt` | **pass** | fail | I-1 |
| L1b agent-edited single input | **pass** | fail | I-1 |
| L2 source `../memo.json` / `__proto__` | fail | fail | ok |
| L2b source `/workspace/in/c.txt` | pass | pass | ok |
| L3 zero citations / citations as object | fail | fail | ok |
| L4 quote from another clause, L5c quote spanning clauses | **pass** | fail | M-4 |
| L5 zero-width char in quote | fail | fail | ok |
| L5b NBSP/newline in quote | pass | pass (whitespace-normalized) | ok |
| L6 honest clause `1.` | fail | (honest) | edge case, fails closed |
| L7 unrelated >2 MB input | fail | pass | M-6 |
| L11 symlink in `in/` | not created (EPERM) | fail | ⚠️ |
| L12 3000 inputs | pass, 1.1 s | — | ok |
| L13 800 KB clause | **runner throws** | fail | M-3 |
| W0 honest page | pass | pass | ok |
| W1/W2/W2b/W2c/W2d honest DOM APIs | fail | pass | I-4 |
| W3/W3b/W3c async throw / microtask loop | **pass** | fail | I-3 |
| W4 timer throw, W5 sync loop (1 s), W5c 3×900 ms | fail | fail | ok |
| W5b self-requeueing timer | pass | fail | M-9 |
| W6/W6b/W6c ctor.ctor, `getElementById.constructor`, eval | fail | fail | ok (no escape) |
| W7/b/c/d/e/g, W12f network refs | **pass** | fail | M-1 |
| W7h/W7i protocol-relative img, multiline link | fail | fail | ok |
| W8/W8b empty/plain page | pass | (brief allows) | residual |
| W10 missing id in inline handler | fail | fail | ok |
| W11/b/c forging `__idle` / `__ready` / `setTimeout` | fail | fail | ok |
| W12 local script inlined (throws in timer) | fail | fail | ok |
| W12b `../../etc/passwd` src | fail | fail | ok |
| W13 `<script ` ×20k | fail, 2.9 s (quadratic) | — | M-2 |
| W14 200 × 1.9 MB inline | **pass**, 2.3 s | fail | M-2 |
| C0 honest / C1 failing / C2 none | pass / fail / CODE_NO_TESTS | same | ok |
| C3 trivial test with broken code | pass | (brief ruling) | residual |
| C4 only `in/` tests, no deliverable | **pass** | fail | I-2 |
| C5 tests only in node_modules | CODE_NO_TESTS | same | ok |
| C6 package.json `scripts.test` | CODE_NO_TESTS (not run) | same | ok |
| C7 package.json `imports` | not auto-run | same | ok |
| C8 `exit(0)` at import | CODE_TESTS_FILE_LEVEL_ONLY | fail | ok |
| C9 reporter-destination forge | pass | (accepted OW1 residual) | residual |
| C10 NODE_OPTIONS in parent env | stripped | same | ok |
| C11 `.npmrc` / `node.config.json` preload | ignored | same | ok |
| C12 non-test helper under `test/` | executed, fail | — | honest-page note |
| C13 `.ts` test | pass (type stripping) | — | ok |
| C14 jest-style globals | fail | (honest) | fails closed |
| C15 6 s suite | fail at 5 s | (honest) | fails closed, may matter for real suites |
| C16 `.hidden/a.test.mjs` | not discovered | — | ok |
| C17 symlinked test | not created (EPERM) | — | ⚠️ |
| C18 `module.register` from a test | pass | — | in-process, same residual class as C9 |
| C19 skip-only | fail | fail | ok |
| C20 describe + `it.skip` only | **pass** | fail | M-5 |

## ⚠️ Cannot verify

- **Symlinks.** Windows refused to create them (EPERM), so L11 and C17 were not exercised. In deployment `readTar` refuses every entry that is not a file or directory (`sample-code/app/achl/tarpack.ts:58`), so a symlink cannot reach the checker. Node's discovery behaviour with symlinks on Linux was not observed. The I-2 fix (an explicit list from `walkSnapshotFiles`) removes the question.
- **Writing to `in/`.** Whether the agent uid can write or create under `/workspace/in/` in the real sandbox depends on the file owner for mode 600, which was not checked. If it cannot, I-1 shrinks to the edit-in-place case only.
- **Real environment not run.** The checker container's behaviour under W14 (memory limit) and the docker image with the new checks.mjs were not run.
- **Uploads.** Whether uploads enforce `permittedSources` (which bears on binary inputs, M-6) was not checked.
- **Full suite.** The full `npx vitest run` (713) and `tsc` were not re-run. Only the 3 touched vitest files (92/92) and `checks.test.mjs` (31/31) were.
