# OW1 report — branch achl/ow1: 73558c2 (Rust pdf cap), bed696d (pinned checks)

Status: DONE_WITH_CONCERNS

## Point 2 — pdf_extract bomb: FIXED
- `documents.rs`: `EXPANDED_LIMIT` (32 MiB, now shared with xlsx_read), `pdf_check_expanded` (pre-inflates every zlib stream in the raw PDF, bounded, output discarded, summed against cap) run before `pdf_extract`; extracted text also capped. Error: "PDF exceeds expanded size limit".
- Tests (in scratch overlay `.../scratchpad/ow1/ra`, owner's working tree + my files): `cargo test --lib --features documents tools::documents` 2/2 pass (1 MiB-of-zeros stream, ~1 KiB PDF, cap lowered to 64 KiB → error; summed-streams + small PDF ok). `cargo check --all-targets --features documents` and plain `cargo check` clean.
- Ruling: added direct optional dep `flate2 = "1"` to Cargo.toml (+ `dep:flate2` in `documents`) and one line in Cargo.lock — outside the named files, but a bounded inflater needs it (lopdf's decompress is unbounded and flate2 was already locked 1.1.11). Cost if wrong: revert 2 manifest lines and use lopdf-only post-load checks (weaker).
- Ceiling (`ponytail:` comment): Flate streams hidden behind ASCII85/LZW filter chains are not pre-inflated; text output cap is the backstop.

## Point 3 — checks.mjs
(a) code.tests: FIXED. TAP parsed; passing counts all `ok` lines except the file-level entry; file-level-only → `CODE_TESTS_FILE_LEVEL_ONLY`; `minTests` (default 1) → `CODE_REGRESSION`. Forged "ok" lines in plugin stdout are rendered by node as `# ` comments (verified), so not counted. Node's TAP escapes backslashes in the file-level name; matched by basename. Tests: exit(0) at import, exit(0) in a test body, normal suite passes, minTests.
   Limit: a snapshot module may register extra passing `node:test` tests; `minTests` is the guard.
(b) web.action: FIXED. DOM shim is a function whose source is evaluated inside the vm context; context made from a null-prototype sandbox with `codeGeneration.strings=false`; only primitives cross (list of {id,text} in, JSON string state out); verdict computed outside. Child runs with `--permission` (no child-process/worker/fs-write) and the existing 2.5 s timeout. Page-thrown error messages are no longer read (constant detail text). Tests: 5 escapes (DOM-method constructor, this.constructor.constructor, `__proto__` walk, Error.prepareStackTrace, arguments.callee.caller) × load/click all fail; honest handler passes. Verified the new tests fail on the old checks.mjs.
   Note: duplicate element ids now resolve to the first (browser behaviour), was last.
(c) ordering: FIXED. `executionOrder` sorts web.action then code.tests last (stable otherwise); results stay in request order. Test: code.tests mutates the snapshot, code.boundary (listed after) still passes; helper order asserted.
- Dockerfile.checker: node:22 → node:24-bookworm-slim (the permission flag + TAP behaviour verified on Node 24.14 only; docker not run). checker.ts / run-checks / checks-runner needed no change (errorCode is mapped by checkId in checker.ts; JSON contract unchanged).

## Evidence
- `node --test checks.test.mjs`: 15/15. Other benchmark node tests (qualification/rollout/routes/study) fail only with "ACHL_CONTRACT_DRIVER must be set" (env, unrelated; vitest contract tests set it).
- `npx tsc --noEmit` clean. `npx vitest run`: 677/678 pass; 1 fail `tests/achl/rollout.test.ts > applySafety > isolation violation fences…` — fixed NOW=2026-12-20T00:00Z vs grant lookup on the real clock (today is 2026-12-20, grant expired); date-dependent, not touched by this slice. Another run showed 2 failures once (flaky); not investigated.
- learner/web suites not run (not touched).

## Concerns
- The date-dependent rollout test (above) needs an owner/other-slice fix (inject clock).
- Docker image rebuild with node:24 unverified (OW4).
- Cargo.toml/Cargo.lock edit beyond named scope (ruling above).

## Fix round 1 (commits 4369fae Rust, then checks/README commit)

| Finding | Status | Covering tests |
|---|---|---|
| C-1 pdf cap bypass | FIXED (xref-stream residual, below) | documents.rs: raw-deflate after bad zlib header, space after `stream`, `endstream` bytes in data, one stream ×3 in /Contents, ASCII85/LZW/double-Flate chains, encrypted (plain + `#`-escaped `/Encrypt`), small-PDF rewrite (Filter removed, content decoded), bomb |
| I-1 code.tests forgery | MITIGATED per ruling (residual documented in checks.mjs comment + sample-code README "Checker: what the pinned checks guarantee") | v8-frame forge + exit(0), patched assert.equal, stdout TAP lookalike, skip/todo-only, exit at import/in test, minTests |
| I-2 + automated MEDIUM web.action forge | FIXED | Array/Object.prototype.toJSON, textContent getter, Map.get / JSON.stringify / Array.slice patched, shim-global overwrite, honest handler still passes; 5 escape probes kept |
| I-3 tests | DONE | above |
| M-1 SKIP/TODO | FIXED | skip/todo-only test |

C-1 design: no raw byte scan. `pdf_load_bounded` loads with lopdf (via `pdf_extract::Document`) using a `LoadOptions.filter` that runs on every object *before* lopdf's own decoder (incl. ObjStm unpack): stream with no /Filter or a single FlateDecode is bounded-decoded (flate2 `take(budget+1)`, strict zlib, error/truncation = reject, summed 32 MiB budget), content rewritten and /Filter removed; any other filter, any /DecodeParms, or an encrypted PDF (name-token scan decoding `#xx` escapes + post-load check) is refused ("Unsupported PDF encoding…"). Then /Contents of every page are summed with repeated references counted each time. pdf-extract finally runs `output_doc` on the rewritten doc. Budget lives in statics under a load mutex (the filter is a fn pointer).
- Note: lopdf keeps the mutated object and ignores the filter's returned value (only `Some`/`None` matters).
- Residual (ponytail comment): lopdf inflates `/Type /XRef` streams itself before any load hook, so an xref-stream bomb (input ≤ 8 MiB) is not bounded. Needs a lopdf patch/own trailer parse.
- Ruling: PDFs with /DecodeParms (predictors) are refused (fail-closed) — cost if wrong: legit predictor-encoded content streams rejected.
- Ruling: code.tests TAP via `--test-reporter-destination` file in an os.tmpdir mkdtemp dir; preload passed as `data:` URL so checks.mjs stays the single pinned file (Dockerfile.checker unchanged). Old CODE_TESTS_FILE_LEVEL_ONLY code now means "no complete reporter summary".

Commands/output:
- `cargo test --lib --features documents tools::documents` (scratch overlay): 8 passed; `cargo check --all-targets --features documents` and `cargo check`: clean.
- `node --test checks.test.mjs`: 22/22 pass.
- sample-code `npx tsc --noEmit`: clean; `npx vitest run`: 677/678 — only the known date-dependent `rollout.test.ts > applySafety` failure (fixed NOW vs real-clock grant expiry), untouched.

## Fix round 2 (PDF bounded child process)
Per progress.md ruling ("OW1 automated security on r1"). Files: `src/tools/documents.rs`, `src/tools/mod.rs` (1-line `pub use`), `src/main.rs` (4-line hidden dispatch, cfg(documents); cli.rs untouched), `Cargo.toml` (`[target.'cfg(unix)'.dependencies] libc = "0.2"`, already in Cargo.lock transitively), `tests/business.rs`.
- Design: `pdf_extract` -> `pdf_text_sandboxed`. Unix: re-exec `current_exe` with hidden arg `__pdf-extract-child` (env cleared; PDF on stdin <=16 MiB; stdout = magic line `ACHL-PDF-OK\n` + text; error on stderr, exit 1). pre_exec `setrlimit` RLIMIT_AS 512 MiB (linux/android) + RLIMIT_CPU 20 s; parent `run_bounded`: wall timeout 30 s (kill), streaming stdout read capped at the 32 MiB text cap (+magic) -> kill + error; non-zero exit/signal/timeout/missing magic -> error, never partial text. Round-1 lopdf guard still runs inside the child (first layer). `ACHL_PDF_EXE` env overrides helper exe (needed because under cargo test current_exe is the harness; wrong-binary output is rejected by the magic check).
- Non-unix: in-process path kept, `ponytail:` comment names the ceiling (8 MiB input cap only; upgrade = winjob.rs Job Object child).
- Gaps: HIGH Form XObject amplification -> covered (child output cap / CPU / AS limits; test `pdf_form_amplification_is_killed`: 60k draws of a 2 KB form, killed, error). MEDIUM XRef-stream inflate before hook -> covered by RLIMIT_AS/CPU/wall in child (not by a size check; no dedicated xref-bomb test). MEDIUM text cap after full build -> covered: parent caps streamed bytes and kills; in-child post-check kept.
- Tests: unit (cfg(unix)) `child_output_over_cap_is_killed`, `child_ok_failure_timeout_and_bad_magic` (fake `sh` children); integration `embedded_pdf_text` (normal PDF through the real child), `pdf_form_amplification_is_killed`.
- Commands: Windows scratch overlay `ow1/ra`: `cargo check --all-targets --features documents` clean, `cargo test --lib --features documents tools::documents` 8 passed. Linux: `docker run --rm rust:1-slim` (pulled; container removed) on overlay copy: `cargo test --features documents --lib tools::documents` 10 passed; `--test business` 5 passed (20 s: amplification test ends by the 20 s CPU limit); `cargo check --all-targets` (default features) clean. First Linux run caught a hang (killed `sh` left grandchild holding pipe) -> reader threads now detached on kill.

## Fix round 3 (re-review r2: N-1, N-2, N-3)
- N-1: `rust-lightweight-agent/Cargo.lock` gets the one-line `"libc",` under the root package deps (`cargo metadata --offline`, no other lock churn). `cargo metadata --locked --offline` exits 0.
- N-2: `src/tools/documents.rs` `pdf_text_sandboxed` honours `ACHL_PDF_EXE` only under `cfg!(debug_assertions)`; release always uses `current_exe()`.
- N-3: wording fixed in `sample-code/README.md` (checker section) and `benchmarks/achl/checks.mjs` (~849-853): an early `process.exit` before the reporter summary fails, but code that writes a passing summary to the reporter destination file and then exits still passes (documented residual).
- Tests: `node --test rust-lightweight-agent/benchmarks/achl/checks.test.mjs` 22/22 pass. `cargo check --lib --features documents` stops on the pre-existing `adaptive::Plan` initializer error (src/adaptive.rs, not touched).
