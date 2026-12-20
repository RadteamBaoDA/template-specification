# OW1 re-review r2: fix rounds 1 and 2 (bed696d..d380662)

The reviewer worked read-only. Probes ran from `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/ow1-rereview/` (`code2.mjs`, `web2.mjs`) against the worktree's `checks.mjs` on Node v24.14.0. Lockfile checks ran on `git archive` copies (`lockchk/` holds HEAD, `lockchk-bed/` holds bed696d). Cargo build and test were not run. Paths below are relative to `.worktrees/achl-ow1/rust-lightweight-agent/` unless stated.

## Finding verdicts

- **C-1: the pdf_extract cap could be bypassed (raw scan ≠ lopdf parse) and memory could run out.** ADDRESSED on unix. The raw byte scan is gone.
  - Every stream is decoded inside lopdf's load filter: bounded zlib, error = reject, one summed budget (`src/tools/documents.rs:56-104`).
  - Anything other than no filter or a single FlateDecode is refused, as is any DecodeParms (`:61-72`).
  - Encrypted PDFs are refused, including `#xx`-escaped names, with a check after load as well (`:30-53`, `:124`).
  - Repeated `/Contents` entries are counted each time (`:127-137`).
  - Everything then runs in the child bounded by rlimits (`:254-276`).
  - Windows keeps the in-process path. This is a documented `ponytail:` ceiling (`:277-282`) and does not apply to the Linux sandbox.
- **I-1: code.tests could be forged in-process.** ADDRESSED as the controller ruled (layered mitigation plus a documented residual).
  - The specific forges now fail: P-A2 (v8 frames plus `exit(0)`), P-A3 (patched `assert.equal`), and stdout TAP lookalikes (`checks.mjs:130-143`, `:849-889`, tests in `checks.test.mjs`).
  - The residual is as cheap as the forge it replaces. Probe `dest_write_then_exit0`: the snapshot reads `--test-reporter-destination` from `process.execArgv`, writes a complete passing TAP summary, then calls `process.exit(0)`, and a wrong implementation gets a **pass**. Probe `dest_write_on_exit`: a `process.on("exit")` handler that rewrites the file and sets `exitCode = 0` also gets a **pass**.
  - So "reads its verdict only from the reporter destination file (an early `process.exit` … fails)" (`sample-code/README.md:281`) and the comment at `checks.mjs:849-853` overstate what the layers achieve. This falls inside the accepted residual class, so it is not reopened (wording fix: Minor N-3 below).
- **I-2: the web.action verdict could be forged in-realm (toJSON / getter), plus the automated MEDIUM (Map.get / JSON.stringify).** ADDRESSED.
  - State is held in closure arrays. The element accessors are frozen and non-configurable. `__text` and `__listeners` are separate getters that return primitives. Four prototypes are frozen before the page runs (`checks.mjs:24-74`). The outer runner checks `typeof` and `Number.isInteger` (`:113-125`).
  - The re-reviewer's probes all **fail** (no forged pass):
    - `let`, `const`, `class` and `function` declarations shadowing `__text`/`__listeners`: SyntaxError or TypeError at load, caused by the non-configurable globals.
    - `var` shadowing and `setPrototypeOf(globalThis)`.
    - Overwriting `__click`.
    - A `Symbol.toPrimitive` object assigned to `textContent`.
    - Redefining `textContent`.
    - A microtask setting the status.
    - A late `String.prototype` patch.
  - The honest handler passes.
- **I-3: no regression tests for the PDF bypasses.** ADDRESSED. Unit tests cover raw deflate after a bad header, whitespace after `stream`, `endstream` inside the data, a stream repeated 3× in `/Contents`, ASCII85/LZW/double-Flate, and encryption with escaped names (`documents.rs` tests). Unix child tests cover the output cap, timeout, bad magic and a killed child. The integration test `pdf_form_amplification_is_killed` is in `tests/business.rs`. The report does not include an XRef-stream bomb test; the rlimits in the child cover that case.
- **M-1: `# SKIP` counted as a pass.** ADDRESSED. Skip and todo `ok` lines are excluded (`checks.mjs:888`), and a test covers skip/todo-only suites.

### Automated findings / rulings

- **OW1 automated security (bed696d), MEDIUM 1: documents.rs parser differential.** ADDRESSED, same evidence as C-1.
- **OW1 automated security (bed696d), MEDIUM 2: `__state` forgeable via in-realm intrinsics.** ADDRESSED, same evidence as I-2.
- **Ruling C-1** (decode through lopdf, refuse encrypted and non-Flate, rewrite content, count multiplicity): implemented as ruled.
- **Ruling I-1** (`--test-isolation=none`, frozen assert/test preload, reporter-file verdict, documented residual): implemented as ruled. The residual is trivially reachable (see I-1).
- **Ruling I-2:** implemented as ruled.
- **r1, HIGH: Form XObject amplification.** ADDRESSED. The child runs under RLIMIT_AS 512 MiB and RLIMIT_CPU 20 s (`documents.rs:264-273`), a 30 s wall limit, and a streamed stdout cap. The test produces an error, never partial text.
- **r1, MEDIUM: lopdf inflates XRef streams before the hook.** ADDRESSED by the rlimits on the child: the child aborts at 512 MiB of address space. No dedicated test.
- **r1, MEDIUM: text cap applied after the full build.** ADDRESSED.
  - The child still builds the whole String before it checks the cap. Child memory is bounded by RLIMIT_AS.
  - The parent reads at most cap + magic + 1 bytes, then kills (`:206-228`).

## Specific assessments

1. **`ACHL_PDF_EXE` (`documents.rs:256`).** Nothing untrusted can set it in the deployed path.
   - The agent process gets its environment from `achl-bridge.py:169-172`, which passes only PATH, HOME and the per-mode allowlist (`ENV_KEYS`: ACHL_GRANT, or OPENAI_*/AGENT_MODEL).
   - Nothing under `src/` calls `set_var`. There is no dotenv loader.
   - Model-driven shell tools can only set the environment of their own children. A shell-launched agent with a chosen `ACHL_PDF_EXE` gains nothing that running that binary directly would not give.
   - The child gets `env_clear()`.
   - Still, a test hook in a release path is a needless knob. It should be test-only: read it only under `cfg(debug_assertions)`. Minor (N-2).
2. **Child-process bounds.** All correct.
   - `pre_exec` calls only `setrlimit` and `last_os_error`, which reads errno and does not allocate. It is async-signal-safe.
   - The stdout cap is enforced while reading (`take(limit+1)`, so memory is bounded), and the poll loop kills on overrun.
   - `kill()` + `wait()` reap the child on both timeout and cap.
   - stderr is read up to 512 bytes and the rest is drained to a sink, so it is bounded and cannot block.
   - The magic prefix is required and the output must be UTF-8. Any non-zero exit or signal is an error, so partial text is never returned (unit test: killed after a partial write).
   - The call runs inside `spawn_blocking` (`tools/mod.rs` `run_blocking`), so the 30 s wait does not stall the runtime.
   - Two Minor gaps:
     - The cancel token is not watched during the wait (≤30 s).
     - `try_wait()?` at `:231` returns without `kill()` in the practically unreachable error case.
3. **Re-forging the web.action shim and the code.tests preload.** web.action: no forged pass in 14 probes; see I-2. code.tests: a 3-line reporter-file forge passes (see I-1). It falls inside the accepted residual and is not new breakage.
4. **Cargo.lock: real defect.** See N-1 under Important below.
5. **Merge risk: low.**
   - `main` (db4cf25) changes `src/tools/mod.rs` (rustfmt at ~881-900) and `documents.rs` (`xlsx_read` returns `sheets`). `git merge-tree main achl/ow1` auto-merges both Rust files and `main.rs` cleanly.
   - The owner's current uncommitted edits on `main` do not touch `tools/mod.rs`, `main.rs`, `documents.rs`, Cargo.toml or Cargo.lock. They touch adaptive*, harness, verification and agent/types.
   - The only merge conflicts (`sample-code/README.md`, `scripts/e2e.ts`, `scripts/evidence.ts`, `tests/evidence.test.ts`) already exist between `main` and the slice base bcdfc41. OW1 adds none.

## New breakage in the fix diff

### Important

- **N-1: the committed Cargo.lock is stale for the new `libc` dependency, so `cargo build --locked` fails.**
  - Cause: d380662 adds `[target.'cfg(unix)'.dependencies] libc = "0.2"` (`Cargo.toml:34-35`) but does not commit the lockfile change. The root package's dependency list in Cargo.lock lacks `"libc"`.
  - Verified: `cargo metadata --locked --offline` on `git archive d380662` gives `error: cannot update the lock file … because --locked was passed`. The same command on bed696d gives exit 0. The resolved diff is exactly one line, `+ "libc",` under `rust-lightweight-agent` dependencies.
  - Impact: `Dockerfile.sandbox:8` runs `cargo build --release --locked`. The `agent-base` image, and so `agent-bench` and `agent-achl`, fail to build. That blocks the e2e run this wave is for.
  - Why it was missed: the implementer's Linux run used `cargo test` without `--locked`, which silently rewrote the lockfile in the overlay.
  - Fix: commit the one-line Cargo.lock update. Optionally make libc `optional` and add it to the `documents` feature, since only the documents module uses it.

### Minor

- **N-2:** `ACHL_PDF_EXE` is honoured in release builds (`documents.rs:256`). Gate it with `cfg(debug_assertions)` (integration tests build in debug).
- **N-3:** `sample-code/README.md:281` and `checks.mjs:849-853` claim that an early `process.exit` "fails". It does not when the snapshot first writes the reporter destination file (probe `dest_write_then_exit0`). Reword: the reporter file is writable by snapshot code; the layers only stop accidental or naive early exits.
- **N-4:** freezing `Object.prototype` in web.action makes some honest pages fail closed. Strict-mode code that assigns a key shadowed on the prototype (e.g. `o.toString = …`) throws at load (probe `honest_strict_class_tostring` → fail). This is the fail-closed direction. Note it in the README or accept it.
- **N-5:** `tests/business.rs:206` calls `std::env::set_var` while other test threads may read the environment, which is UB on glibc. Use a `OnceLock`/`Once` before any spawn, or set it via `[env]` in `.cargo/config.toml`.
- **N-6:** the cancel token is not observed inside `run_bounded`'s poll loop (`documents.rs:222-234`), so an aborted call keeps its child for up to 30 s.

## Out-of-scope observations

- Concurrent `pdf_extract` calls each get their own 512 MiB child. The ceiling is N × 512 MiB, bounded only by the container's memory limit.
- `pdf_form_amplification_is_killed` costs about 20 s of CPU per run, because it ends on RLIMIT_CPU and not on the output cap: the child builds the whole String before writing anything.

## Verdict

**Fix round:** every finding is addressed (I-1 per ruling, with a trivially reachable residual), but **one new Important breakage remains open: N-1**, the stale Cargo.lock that breaks `cargo build --locked` in `Dockerfile.sandbox`.
