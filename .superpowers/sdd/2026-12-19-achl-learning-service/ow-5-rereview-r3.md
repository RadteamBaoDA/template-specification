# OW5 re-review, fix round 3 (c8adb7f..ec56100)

Read-only. Inputs: ow-5-brief.md, ow-5-rereview-r2.md, ow-5-report.md "Fix round 3", `review-c8adb7f..ec56100.diff` (4ef4abc + the controller's ec56100), worktree `.worktrees/achl-ow5` @ ec56100. Suites were not re-run.

Probes (scratch `rr3/`):
- `node --test --test-reporter=junit` on Node v24.14.0 with every testcase kind: pass, fail, skip, skip with a message, todo, todo that passes, describe/it, `t.test` subtests, a diagnostic, `>`/`=>`/`"`/`&`/`<`/`'`/newline in names, and markup injected through a diagnostic.
- Node 24's own `escapeAttribute`/`escapeContent`/`escapeComment` source, read via `process.binding('natives')`.
- `runPublicChecks` web.load on three `parentElement` pages.

### Node 24 junit format (as observed)

- **Self-closing `<testcase …/>` means passed.** Only a passed test renders this way.
- **A child element means not passed.** These render as an open tag plus a child:
  - failed: `failure="…"` attribute plus a `<failure>` child
  - skipped: `<skipped type="skipped"/>`
  - todo, including a todo that passes: `<skipped type="todo"/>`
- **A test with subtests and a `describe` suite** render as `<testsuite>`. Their subtests and `it`s are self-closing testcases, consistent with C1/C2.
- **Attribute escape** is `\n→&#10;`, then `"→&quot;`, then `&(?!#\d+;)→&amp;`, then `<→&lt;`:
  - `"` comes out as `&amp;quot;`, because Node double-escapes it.
  - `>` and `'` stay raw.
  - Failure bodies are escaped with `escapeContent`, so `<` becomes `&lt;`.
  - Diagnostic comments are escaped for `--` only.

### Finding verdicts

- **N-7 (Important, `>` in test names drops the testcase): ADDRESSED.**
  - The attribute-wise regex `/<testcase\b((?:\s+[\w:.-]+="[^"]*")*)\s*\/>/g` matches `name="pass a => b > c"`, `name="n&#10;l"` and the `&amp;quot;` name.
  - Each attribute ends unambiguously at `"`, so backtracking is linear in the attribute count. There is no ReDoS.
  - The test covers `=>` and `>`.
- **ec56100 (count only self-closing testcases): CORRECT against Node 24.**
  - Failed, skipped, todo and cancelled testcases all carry a child, so they are excluded.
  - Every passing testcase observed is self-closing, including one that emitted a diagnostic, because the comment is a sibling.
  - The count matches what `summary.pass` treats as a pass. The one exception is a parent test with subtests, which counts its subtests (the accepted C2 behaviour).
- **N-8 (Minor, run-contract wording for web): ADDRESSED.**
  - `UNCHANGED_NOTE` is appended only when `requiredChecks` (`oneshot.ts:344`, which is `userChecks`) includes `code.tests_workspace`.
  - Positive assertion: the workbuddy_code test contains the note. Negative assertion: the lab_legal test does not.
  - Digests are unchanged, because the message is per run.
- **N-6 `parentElement` (Minor): ADDRESSED as asked.** Probe `oneLevel` passes, and so does `document.body.parentElement`. It does introduce N-9.

### New issues in the fix diff

- **N-9 (Minor, honest-page fitness): the `parentElement` chain never ends.**
  - Every access returns a new `inert()`, and an inert element has its own inert parent.
  - So `let n = el; while (n.parentElement) n = n.parentElement;` loops until the 1 s vm timeout and ends in fail WEB_ACTION. Probe `walkToRoot`: 1051 ms, fail. Before r3 the same page passed, because `parentElement` was null.
  - Each step also appends to `ids`/`texts`/`handlers`. That growth is bounded by the timeout.
  - Fix: one lazily created root inert element whose `parentElement` is `null`, and every other element's `parentElement` returns that root. Reusing `docObj.documentElement` as the root with `parentElement: null` would also do.
- **N-10 (Minor, correctness): the r3 decode order mis-decodes `"` in the test file path.**
  - Node writes `"` as `&amp;quot;`.
  - With `&amp;` decoded last, `&amp;quot;` decodes to `&quot;`, not `"`. A user test file whose path contains `"` is therefore not counted: false CODE_REGRESSION on Linux, where such names are legal.
  - My r2 side note ("decode `&amp;` last") was wrong for Node's actual escaping. The old order handled `"`, but broke a literal `&lt;` in a name.
  - Exact inverse of Node's escape: `&lt;`→`<`, then `&amp;`→`&`, then `&quot;`→`"`, then `&#10;`→`\n`.
  - Simpler alternative: escape each `mine` path with Node's `escapeAttribute` and compare the raw attribute text.
  - These filenames are rare, hence Minor.

No Critical or Important issues.

### Out-of-scope observations

- `escapeComment` only replaces `--`, so a diagnostic comment can carry a literal `<testcase name="F" file="…"/>`. The new regex counts it, and the old regex counted it too.
  - Only in-process code can emit diagnostics: `t.diagnostic`, or the reporter stream, since the run uses `--test-isolation=none`. That is the accepted OW1 in-process residual, so this is not a new vector.
  - One-line hardening: `xml.replace(/<!--[\s\S]*?-->/g, "")` before matching. Comment bodies cannot contain a raw `-->`, because Node writes `&#45;&#45;`.
- The count depends on the testcase `file` attribute, which Node 24 emits.
  - Node 22.24 (the stale local `agent-sample-checker:local`/`:ow4` images, and `Dockerfile.bench`) emits no `file`. Under Node 22, `passed` would be 0, so every user code run would fail CODE_REGRESSION.
  - `Dockerfile.checker` pins `node:24-bookworm-slim`, and only the checker runs `checks.mjs`, so this is fine today.
  - Worth a comment, or a guard that returns unavailable when there are testcases but none carries `file`.

### Verdict

N-7, N-8 and N-6 `parentElement` are addressed, and ec56100 is correct against Node 24's reporter. There are two new Minors:
- N-9: a `parentElement` walk to the root now times out.
- N-10: `"` in a test file path is mis-decoded.

Both are one-to-three-line fixes.

**Round verdict: clean.** No Critical or Important issues. N-9 and N-10 are optional Minors.
