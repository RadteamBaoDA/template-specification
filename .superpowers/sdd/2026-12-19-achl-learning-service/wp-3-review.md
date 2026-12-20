# WP-3 review (checker checks + Rust pdf) — a8d831b..2179cda, branch achl/wp3

Reviewer: analyst (read-only). Sources: code-defects-triage.md §5/§6 WP-3, wp-3-report.md, review-a8d831b..2179cda.diff, worktree source at 2179cda, `sample-code/app/achl/checker.ts` / `projector.ts` / `rollout.ts` for downstream handling. Regex probes in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/wp23/probe.mjs` (copies of the shipped patterns).

## Spec / triage compliance

| Item | Verdict | Note |
|---|---|---|
| B30 | PASS (partial coverage) | Listed vectors added and tested. Gaps and new false positives in F-2/F-3. |
| B31 | **PASS with regression** | Quote now scoped to the clause, but the section ends at any inline "Clause x" (F-1). |
| B32 | PASS | Inputs read lazily, only when cited; unreadable cited input fails; unrelated 3 MB/binary input ignored (tested). |
| B33 | PASS | Shared `jsScripts` in both children; `type` case-insensitive, trimmed; `""`/JS MIME/`module` run; `ld+json`, `text/babel`, `importmap`, params (`; charset=`) skipped — matches the HTML "JavaScript MIME type essence match" rule. Edge gaps in F-4/F-5. |
| B34 | PASS | `(?:^\|\s)src` (slice starts at `<script`, so `\s` is what matters). |
| B35 | PASS | `__idle` resumable via closure index `p`; cap of 1000 callbacks is cumulative across both passes; every `run` has a 1 s vm timeout; a throw in the second pass is caught → `done(false)` (process.exit, no later immediate). A microtask loop still blocks the immediates and is killed by the parent timeout (= fail). Cannot hang. Still depth-2 only (promise→timer→promise→timer is not drained) — acceptable, triage asked for one extra pass. |
| B36 | PASS | See adjudication; F-6 is ordering hygiene only. |
| B37 | PASS (justified deviation) | OnceLock unreachable from integration tests (private module); debug-only sibling lookup instead, `set_var` removed. See adjudication. |
| B38 | PASS | See adjudication. |

### B36 adjudication — `unavailable` cannot help promotion

Downstream: `checker.ts:evaluate` never turns an `unavailable` mandatory check into `pass` (fail > unavailable > pass) → code `CHECK_UNAVAILABLE` → `projector.classify` = `excluded` (out of the quality denominator) → in `rollout.ts` it adds to the candidate's missing-check rate (`RESOURCE_OR_MISSING_GUARDRAIL` hold) and is not `verified`, so it lowers `candidateOpRate` (hold, `STAGE_HOLD_TIMEOUT_7D` revert at 168 h). So an `unavailable` run blocks expansion; it never advances a canary.

Could an attacker turn a failing run into `unavailable` by suppressing `file=`? Only by tampering: a genuine test failure makes `node --test` exit non-zero, `execFileSync` throws and the check returns `fail CODE_REGRESSION` before the junit is read (`checks.mjs:1066`). Reaching `countOwnPassed` with failures requires the snapshot to force exit 0 and rewrite the reporter files — the documented RESIDUAL (`:1048-1052`), which already lets it forge a `pass` (TAP summary + junit with `file=`). `unavailable` is a strictly weaker outcome, so B36 adds no capability. `engines.node >=24` also makes the null path a misconfiguration-only branch.

### B37 adjudication

`#[cfg(debug_assertions)]` on the statement compiles the lookup out of release; `[profile.release]` does not re-enable debug assertions and `Dockerfile.sandbox` builds `--release`, so the sandbox binary always re-execs `current_exe`. In debug builds the sibling is used only when `current_exe`'s parent dir is literally `deps` and `<parent-of-deps>/rust-lightweight-agent[.exe]` is a file — dev/test layout only. Read-through of the unix-only code: `is_some_and(|n| n == "deps")` (`&OsStr == &str` via `OsStr: PartialEq<str>`), `Option<PathBuf>::filter`, `cfg_attr(..., allow(unused_mut))` on the `let`, and a `cfg` attribute on an expression statement are all valid on edition 2024. Same pre-existing limit as before: `cargo test --release` on unix re-execs the test harness (fails the pdf tests), unchanged.

### B38 adjudication

`cancel.is_cancelled()` is polled every 5 ms in the same loop as the cap/wall checks; on cancel: `child.kill()` then `child.wait()` — the direct child is reaped, no zombie. The child is the re-exec'd agent (no grandchildren expected); reader threads stay detached as before; the stdin writer gets EPIPE (Rust ignores SIGPIPE), not a signal. Error string matches the other cancel paths (`"Operation aborted"`). Only caller `execute` passes its `cancel`; the non-unix stub takes `_cancel`. Reads correct for Linux; the controller's Linux compile is the remaining confirmation.

## Findings

| # | Sev | Where | Finding | Fix |
|---|---|---|---|---|
| F-1 | **Important** | `checks.mjs` legal (`rest.search(/\bClause\s+\S/i)`) | New false-fail class on honest legal memos: the clause body ends at the first inline cross-reference. "Clause 3 Subject to Clause 5, the Supplier shall indemnify the Customer." cited as Clause 3 with quote "the Supplier shall indemnify the Customer" → `LEGAL_SOURCE` fail. Cross-references inside clauses are routine in contracts; the ponytail note names the ceiling but this inverts precision on common input. Also the heading match takes the first occurrence, so a preamble "see Clause 5" before the real heading scopes the wrong span. | Split sections on line-anchored headings in the raw text before `wsNorm` (`/^\s*Clause\s+(\S+)/gim`), then normalize each section and search the quote in the cited one. |
| F-2 | Minor | `checks.mjs` web.load network scan | Still missed (probe, all `false`): `<input type=image src=https://…>`, `<track src>`, `<frame src>`, `imagesrcset`, unquoted `srcset=https://…`, CSS `image-set("https://…")`, entity-encoded scheme (`src="&#104;ttps://…"`), tab/newline inside the scheme (`ht\ttps:`), backslash-relative (`\\host/a`). | Add `input\|track\|frame` to the tag list, `imagesrcset` and unquoted srcset; decode numeric entities and strip `\t\r\n` before scanning (or state the remaining limits in the `limitations` text). |
| F-3 | Minor | same | New false positives on honest pages (probe, all `true`): `data-background="https://…"` / `data-poster` (`\b` matches after `-`, the B34 bug class), `new URL("https://…")` in a script (`url\(` is case-insensitive), prose containing `url(https://…)` or `import("https://…")`. | Use `(?<![\w-])` before attribute names; make the `url(` test case-sensitive or limit it to `<style>` bodies and `style=` values. |
| F-4 | Minor | `jsScripts` type regex | `(?:^\|\s)type\s*=` also matches inside another attribute's value: `<script data-x=" type=text/plain">throw 1</script>` is skipped by the checker but run by a browser (false pass). | Parse attributes as `name=value` pairs (as `countOwnPassed` does) and read the `type` name only. |
| F-5 | Minor | `inlineLocalScripts` (`rep = \`<script>${code}</script>\``) | Inlining drops the opening tag's attributes: `<script type="text/plain" src="a.txt">` becomes a JS script (browsers never fetch/run it → false fail), and `type="module"` loses module semantics. Also legacy JS MIME types (`text/jscript`, `text/livescript`, `text/javascript1.x`) are skipped though browsers run them (nit). | Skip non-JS-typed scripts in `inlineLocalScripts`, or keep the original attributes minus `src` in `rep`. |
| F-6 | Minor | `checks.mjs:1102-1103` | `passed === null` returns `unavailable` before the `failed/summary.fail/cancelled` test, so a run that reports failures and lacks `file=` is `unavailable` instead of `fail`. Not exploitable beyond the accepted RESIDUAL (see B36 adjudication), but the order is backwards. | Evaluate the failure condition first; return `unavailable` only when the count is the sole missing input. |
| F-7 | Minor | `documents.rs` test `cancelled_token_kills_the_child_promptly` | `< 200 ms` includes `fork/exec` of `sh`; on a loaded Linux CI this can flake. Also an already-cancelled token still spawns the child. | Check `cancel.is_cancelled()` before `spawn()` (no child at all) and relax the bound to ~1 s. |

## Verdict

**Changes required** — F-1 (honest legal outputs now fail on routine cross-references). F-2..F-7 are Minor and can be fixed in the same pass or deferred with the limitation stated.
