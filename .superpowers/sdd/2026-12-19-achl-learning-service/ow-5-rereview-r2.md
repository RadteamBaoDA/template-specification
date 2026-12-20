# OW5 re-review r2 (8a7542e..c8adb7f, fix commit c8adb7f)

Read-only. I read the diff file once. Probes are in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/ow5-rereview/` (`r2.mjs`, `r3.mjs`, `j.mjs`) and reuse `h.mjs`, which imports the worktree `checks.mjs` through `runPublicChecks`. Node v24.14.0 on Windows. The test suites were not re-run: the report claims 43/43 and 719/719, and the diff is consistent with that.

Paths: `checks.mjs` = `.worktrees/achl-ow5/rust-lightweight-agent/benchmarks/achl/checks.mjs`. `oneshot.ts` = `.worktrees/achl-ow5/sample-code/app/achl/oneshot.ts`.

## Finding verdicts

Verdicts are measured against "Ruling OW5 r2" and "OW5 automated security on r1" (progress.md:356, :364).

- **N-1 (an honest code agent fails user runs): ADDRESSED.**
  - (a) `oneshot.ts:200` adds `RUN_CONTRACT`. It is appended at `:362` only when inputs exist. The seed fragments are untouched, so the digests do not change. The test at `oneshot.test.ts:333` asserts the line is present.
  - (b) `checks.mjs:1171-1210` lays the files down in this order: non-test inputs (with `in/` stripped), then the deliverable, then the protected originals.
  - At least one non-test deliverable file outside `in/` is required (`:1201`).
  - Probe R3-equivalent: the honest agent writes only `calc.mjs`, the user test imports an unchanged `util.mjs` → pass (the checks.test case).
  - Other layouts pass too: C3 (`in/test/` dir), C4 (`.cjs`), C5 (`.ts`) and C10 (test in `sub/` importing `../calc.mjs`).
  - New residuals: N-7 (count parsing) and N-8 (the contract wording for web).
- **N-2 (restaging on fixture runs): ADDRESSED.**
  - `oneshot.ts:792` restages only when `plan.session` is set.
  - The only `session: true` plan is the user run (`:369`). Eval (`:476`) and editor (`:532`) plans are false.
  - With zero inputs, a user run still drops `in/*`, so I-1 stays closed.
  - Test: `oneshot.test.ts:446`.
- **N-3 + automated #1 (agent-triggerable throw → unavailable): ADDRESSED.**
  - Copy, overlay and read errors → `fail` CODE_REGRESSION (`checks.mjs:1205-1206`).
  - A file/dir conflict with a protected path → fail (`:1199`).
  - Probe C8 (deliverable file `lib` vs input dir `in/lib/`) → fail CODE_REGRESSION, not unavailable.
  - `mkdtempSync` stays outside the try, so internal errors still reach the runner catch, as the ruling says.
  - Restaging drops the exact key `in` (`oneshot.ts:794`). Test: `oneshot.test.ts:333`.
- **N-4 (parent-side cost from the inline count): ADDRESSED.** `checks.mjs:1147` caps local inlined scripts at 256 → throw → `fail` (the catch is at `:1227-1228`). The test with 300 scripts finishes in under 2 s.
- **N-5 (shallow settle pass):** DEFERRED per the ruling. Not verdicted.
- **N-6 (honest pages that fail closed): PARTIALLY.** All but one ruled item are addressed:
  - element `querySelector` → inert (`:85`)
  - `getElementsBy*` on elements and the document (`:87`, `:118`)
  - `style.setProperty`/`removeProperty`/`getPropertyValue` (`:75`)
  - frozen `localStorage`/`sessionStorage` (`:130-133`)
  - `?query#hash` stripped (`:1148`)
  - unquoted `src` inlined and executed (`:1143`; the failing script → fail)

  The gap is `parentElement`, set to `null` at `:79`. The r1 suggestion was an inert element. Probe F10 (`getElementById('go').parentElement.classList.add('x')`) still → fail WEB_ACTION. A real element always has a parent, so honest code that dereferences `parentElement` fails closed. Fix: `defProp(el, "parentElement", { get: () => inert() })`. Minor.
- **Automated #2 (test helper deps not restaged): ADDRESSED.**
  - `PROTECTED_DIR_RE` (`:1169`) and `isProtected` (`:1185`) cover `test/`, `tests/`, `__tests__/`, `fixtures/` and `__fixtures__/`.
  - A changed shadow → fail (`:1198`). An identical copy is fine. The originals are laid last.
  - The agent's legitimate patch is not erased, because non-test inputs sit under the deliverable.
- **Automated #3 (minTests counted tests from non-user modules): PARTIALLY.**
  - Attribution by junit `file` works. Tests registered by an imported module are not counted, per the test at `checks.test.mjs`.
  - describe/it (C1) and `t.test` subtests (C2) count correctly against minTests 2.
  - Skip/todo-only runs → fail (C9).
  - However, the junit parse drops honest tests whose names contain `>`. See N-7.

## New issues in the fix diff

- **N-7 (Important, correctness): an honest user test whose name or describe name contains `>` (incl. `=>`) is not counted, so the run fails with CODE_REGRESSION.**
  - Node 24's junit reporter does not escape `>` inside attribute values. `node --test --test-reporter=junit j.mjs` emits `<testcase name="a > b" ... file="..."/>`.
  - The regex at `checks.mjs:1068`, `/<testcase\b[^>]*?\sfile="([^"]*)"[^>]*\/>/g`, stops at that `>`. The testcase is not matched, so `passed=0`.
  - Probes: N2 `test('add(1,1) => 2', …)` → fail, `pass=0, fail=0`. N3 `'a > b'` → fail. N4 (`"`), N5 (`<`), N6 (newline), N7 (space in the file name) and N8 (non-ASCII file name) → pass.
  - The ruling cared about quality-failure skew. Names like "f(x) => y" and "returns > 0" are common in user tests, so they become quality failures.
  - This is not a forging vector: `<` and `"` are escaped, so no attribute or element can be injected.
  - Fix: parse attribute-wise. Raw `"` never occurs inside a value (Node emits `&amp;quot;`). For example: ``for (const m of xml.matchAll(/<testcase\b((?:\s+[\w:.-]+="[^"]*")*)\s*\/>/g)) { const f = /\sfile="([^"]*)"/.exec(m[1]); … }``.
  - Add one test with a `=>` name.
  - Side note: the entity decode at `:1069` decodes `&amp;` first, which double-decodes `&amp;quot;` → `"`. This is harmless for real paths. Decoding `&amp;` last is the correct order.
- **N-8 (Minor, fitness): the run-contract line is family-agnostic, but "Unchanged inputs need not be copied" is only true for `code.tests_workspace`.**
  - `RUN_CONTRACT` (`oneshot.ts:200`) is appended for every family that has inputs.
  - `workbuddy_web` (`userChecks: ["web.load"]`) reads the root `index.html` / `entryFile` and the local scripts from the deliverable tree only. Inputs under `in/` are not layered there.
  - So a web run with an attached `index.html` + `app.js`, where an honest agent follows the contract and writes only the changed `app.js`, fails with WEB_ACTION ("entry HTML missing").
  - Fix (either):
    - drop the last sentence, or emit it only when `template.family === "workbuddy_code"`; or
    - lay the non-test `in/` inputs under the deliverable in `checkWebLoad` too.

  The message is per-run, so neither changes a digest.

## Security and AR-1 notes on the diff (no finding)

- Untrusted snapshot handling: the snapshot is walked with `walkSnapshotFiles`, which rejects symlinks. Writes go only under the `mkdtemp` work dir and use `rel.split("/")` from safe tar names. The prefix-conflict loop is O(deliverable × protected) and is bounded by the tar limits.
- I tried to escape the new stubs (`localStorage.constructor.constructor`, `style.setProperty.constructor`). W6 and W7 both throw → fail, with no escape: codeGeneration is off and the stubs live in the context realm.
- AR-1: every new `detail` string is fixed text or a count (`:1198-1206`, `:1076`). No file name, user content or hash appears in a detail or log. The junit XML sits in `outDir` and is removed in `finally`. `RUN_CONTRACT` is fixed text.
- The `mine` set lowercases paths (`:1066`). On case-sensitive Linux, a module named `CALC.test.mjs` would be attributed to `calc.test.mjs`. That module has to be in-process code, which already falls under the accepted OW1 in-process residual, so this is not a new vector.
- `plan.inputs` are restaged only on user runs. This was confirmed above (`oneshot.ts:792`, session flags at `:369/:476/:532`).

## Out-of-scope observations

- `getComputedStyle()` returns `{}` with no `getPropertyValue`. Probe W5 → fail. Same fitness class as N-6, but outside the ruled list.
- The `\bsrc` regex (`:1143`) also matches `data-src=`, because `-` gives a word boundary. So `<script data-src="lazy" src="a.js">` → "script source missing" → fail (W4). This predates the fix for quoted values.
- `src=""` / `src="?v=1"` → fail with WEB_ACTION, not unavailable (W1/W2). That is fine.
- The C4 guard is satisfied by any non-test file, so `notes.md` alone counts. Together with the ruled layering, a deliverable that changes no code passes whenever the user's original code already passes the user's tests (C7). This follows the ruling: "no change needed". Noted only.
- `<script type="application/ld+json">` still runs as JS. This predates the fix and was not ruled.

## Verdict

- N-2, N-3/automated #1, N-4 and automated #2: ADDRESSED.
- N-1: ADDRESSED.
- N-6 and automated #3: PARTIALLY.
- N-5: deferred.

There is one new Important issue, **N-7**: the junit parse undercounts honest tests whose names contain `>`, which produces false CODE_REGRESSION results. There are also two Minors: N-8 (the web contract wording) and N-6 `parentElement`.

**Round verdict: needs fix.** N-7 is a one-regex fix plus one test. N-8 and the `parentElement` getter are one-liners.
