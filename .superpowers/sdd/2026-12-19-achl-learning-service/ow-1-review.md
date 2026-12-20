# OW1 review: branch achl/ow1, commits 73558c2 + bed696d (diff bcdfc41..bed696d)

Reviewer: read-only security review. Node probes under `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/ow1-review/` (`web.mjs`, `diag.mjs`, `code.mjs`) ran against the worktree's `checks.mjs` on Node v24.14.0. Rust code reviewed against lopdf 0.42.0 / pdf-extract 0.12.1 source in the local cargo registry. Cargo was not run.

## Verdicts

- **Spec: ❌.** (b) web.action and (c) ordering meet their constraints. The JSON output contract is unchanged. Two constraints fail against an adversary:
  - (a) A module that calls `process.exit(0)` at import still gets a pass if it first forges the runner's v8 protocol events (probe P-A2).
  - pdf_extract can still run out of memory: the pre-scan has at least six trivial bypasses (C-1).
- **Quality: ⚠️ acceptable with fixes.** The diffs are small, readable and well tested on the paths they target. The PDF pre-scan has the wrong shape: it scans raw bytes while lopdf parses objects. The "text cap is the backstop" claim is false.

Finding counts: Critical 1, Important 3, Minor 4.

## Findings

### Critical

**C-1: the `pdf_extract` cap can be bypassed and the process can still run out of memory.**
- Where: `rust-lightweight-agent/src/tools/documents.rs:22-58` (`pdf_check_expanded`), `:60-67` (`pdf_text`).
- The pre-scan finds streams by searching raw bytes and inflates only data that starts with a valid zlib header. lopdf parses and decodes streams differently. Each mismatch below is a bypass, confirmed in lopdf 0.42.0 source:
  1. **Raw-deflate fallback.** lopdf `object.rs:857-866`: when zlib decoding fails with empty output, lopdf retries `DeflateDecoder::new(&input[2..])`. Two junk header bytes plus a raw deflate bomb fail the pre-scan's header check (`documents.rs:44`), so the stream is skipped. lopdf then inflates it with no bound. This is a 2-byte change.
  2. **Whitespace after `stream`.** lopdf `parser/mod.rs:342` accepts `stream` followed by spaces or tabs and then an EOL (`space0, eol`). The pre-scan strips only `\r` and `\n` (`:32-37`). So `seg[0] == b' '`, the header check fails, and the stream is skipped.
  3. **`endstream` bytes inside the compressed data.** lopdf reads exactly `/Length` bytes (`parser/mod.rs:355`). The pre-scan cuts the stream at the first literal `endstream` (`:38-41`). A non-final stored deflate block containing the text `endstream` truncates the scanned segment, so almost nothing is counted. lopdf then inflates the full bomb.
  4. **One stream referenced many times.** lopdf `document.rs:589-601` (`get_page_content`) concatenates the decompressed bytes of every entry in `/Contents`, including repeats. pdf-extract calls it for each page (`lib.rs:2418`). The pre-scan counts each stream once, so a 31 MiB stream listed 100 times in `/Contents` (or used by 100 pages) builds a buffer of about 3 GB from a PDF of about 1 KB.
  5. **ASCII85, LZW and filter chains.** lopdf `object.rs:808-810`. This is the implementer's own `ponytail:` ceiling. Flate inside ASCII85 only grows the file by 25%, so the bypass is trivial.
  6. **Encrypted PDFs.** pdf-extract calls `maybe_decrypt` (`lib.rs:2264`), which decrypts with an empty user password before decompression. The pre-scan sees ciphertext, finds no zlib header, and skips the stream.
- The text cap (`:63`) is **not** a backstop. `decompressed_content()` allocates the whole output before any text exists.
- **Fix (keep it small and fail-closed):**
  - (a) In the raw scan, accept the same stream start as lopdf: skip `[ \t]*` and then one EOL.
  - (b) Inflate `&data[start..]` up to the end of the stream instead of cutting at `endstream`. The zlib decoder stops by itself at its end marker, and the bound still applies.
  - (c) When the zlib header is invalid, run the same fallback lopdf runs: a bounded `DeflateDecoder` on `[start+2..]`.
  - (d) Refuse with a clear error any PDF that has `/Encrypt` in the trailer, or any stream whose `/Filter` is anything but absent or exactly `/FlateDecode` (covers LZW, ASCII85 and chains): "unsupported PDF encoding". This is better than skipping those streams.
  - (e) Once the scan has passed, every stream is ≤ cap. Then `pdf_extract::Document::load_mem` (re-exported lopdf) is safe. For each page, add up `get_page_contents(page)` with repeats counted, using `decompressed_content().len()`. Each call is now bounded and its memory is freed straight away. Refuse when the total exceeds the cap, then call `pdf_extract::output_doc` with the same doc.
  - Add one unit test per bypass: 1, 2, 3, 4 and an ASCII85 case.
- Residual risk, mentionable as a `ponytail:` note: Form XObjects called again and again with `Do` (`lib.rs:1860-1868`) decompress again on every call. This costs CPU, not memory, because each buffer is dropped.

### Important

**I-1: code.tests can still be forged by in-process code. The binding constraint "exit(0) at import must fail" is broken by a 6-line variant.**
- Where: `rust-lightweight-agent/benchmarks/achl/checks.mjs:800-840`.
- How the forge works: `node --test` runs each test file in a child process. The child reports results to the parent as in-band v8-serialized frames on stdout. A snapshot module can write those frames itself with `v8.DefaultSerializer` and `fs.writeSync(1, …)`, for example `{type:"test:pass",data:{name,nesting:0,…}}`, and then call `process.exit(0)`.
- What the runner then does: it counts the forged children and leaves out the file-level entry. The TAP output reads `ok 1 - adds` / `ok 2 - adds neg` / `# pass 2` and the process exits 0. The verdict is **pass**, although the implementation is wrong (probe P-A2).
- Same class of attack: `assert.equal = () => {}` from the module under test also passes (P-A3).
- No TAP-level fix can close this. The assertions run in the same process as untrusted code.
- **Fix:** an owner decision is needed. Either:
  - accept and document: code.tests is a public smoke gate that is not tamper-proof, so no promotion decision may rest on it alone, and say so in the spec/plan; or
  - redesign: the trusted parent runs the assertions and calls the snapshot code across a process boundary (a child under `--permission`, with only JSON crossing).
- Cheap partial step: none worth adding, since the assert monkeypatch is simpler than the protocol forge.

**I-2: the web.action verdict can be forged from inside the realm. There is no escape, but the result is a false pass with no click listener.**
- Where: `checks.mjs:25-50` (`webShim`), `:78`, `:85`.
- How: `__state` reads `els.get(...)` (`Map.prototype.get`) and `JSON.stringify` of an array when it is called, after page code has run. So:
  - `Array.prototype.toJSON = function(){ return ++n>1 ? ["submitted",1] : ["idle",1] }` gives a **pass** with no listener registered at all (P-B forge_toJSON).
  - A `textContent` getter defined on the status element also gives a **pass** (P-B forge_getter). Defining a getter was also possible on the old code. The toJSON path is new.
- Only primitives cross, so this is reward hacking, not a sandbox escape.
- **Fix:**
  - In `webShim`, keep `statusText` and `clickCount` in closure variables, and keep the listener arrays in closure.
  - Build each element as a frozen object whose `textContent` accessor reads and writes the closure variable.
  - Have `__click` use an indexed `for` loop over the closure array.
  - Have `__state` return a plain concatenation such as `clickCount + "\n" + statusText`: no `JSON.stringify`, no `Map` lookups, no prototype methods at call time.
  - Outside the vm, check `typeof text === "string"` and that `clicks` is an integer.

**I-3: the PDF fix tests only the cases the pre-scan already handles.**
- Where: `documents.rs:202-245`.
- Both tests use well-formed `stream\n` + zlib data, so none of the C-1 bypasses is covered. Add the regression tests listed under C-1.

### Minor

**M-1: `# SKIP` results count as passes.**
- Where: `checks.mjs:818-822`.
- A suite where every test is skipped passes (P-A skip_only). This goes against "≥1 *passing* nested subtest".
- Fix: do not count lines that match `/ # SKIP\b/i` or `/ # TODO\b/i`. A failing `# TODO` is currently counted as a failure, which is stricter than TAP. That is harmless; keep it or exempt it.

**M-2: changes outside the file scope.**
- `Cargo.toml` (`flate2 = { version = "1", optional = true }`, `dep:flate2` in `documents`) and `Cargo.lock` (+1 line, already-locked 1.1.11).
- **Ruling: accept.** A bounded inflater needs a direct dependency. lopdf has no bounded API. The version is unchanged and the dependency only applies under the `documents` feature.
- Tell the owner, because the brief said "commit only documents.rs" and `rust-lightweight-agent/` is owner-gated.

**M-3: `Dockerfile.checker` moved to node:24.**
- **Ruling: accept.** It matches `package.json` `engines: >=24` and `Dockerfile.e2e`. The TAP file-level behaviour that (a) relies on was verified only on Node 24. On Node 22.0-22.12, `--permission` is not recognised (it was `--experimental-permission` before 22.13); web.action would then fail closed, never pass.
- `Dockerfile.bench` stays on node:22. It does not run checks, so that is fine.
- The image is not built (OW4).

**M-4: a detached grandchild from code.tests still runs while checks-runner writes its JSON line.**
- (c) protects the other checks' reads, which is what the brief asks for.
- On Linux, a uid-1000 grandchild can still write to `/proc/<runner>/fd/1`. That produces 2 lines, which `run-checks.mjs` rejects, so the result is "unavailable": fail-closed denial of service, not a forged pass.
- If the host's `ptrace_scope` is 0, the grandchild could ptrace the same-uid runner.
- This is outside the slice. Note it for OW4 / the owner. The cheap hardening is for checks-runner to SIGKILL every uid-1000 process except itself after code.tests and before writing.

## Probe results (Node v24.14.0)

### web.action (`web.mjs`, `diag.mjs`)

Escape attempts: every one ended in **fail**, and `process` was never reached:

| Probe | Result |
|---|---|
| `Error.prepareStackTrace`: `s.constructor`, `s[0].constructor`, `e.constructor`, `getThis()`/`getFunction()` on all frames | fail |
| Property descriptor of `document` on the global | fail |
| `Object.getOwnPropertyDescriptors(globalThis)`, every value/get/set | fail |
| `Reflect.ownKeys(globalThis)` walk | fail |
| Prototype of `globalThis` | fail |
| Async and generator function constructors | fail |
| RangeError from stack overflow | fail |
| Inner `Function`/`eval` | blocked (EvalError confirmed) |

The probes were not vacuous. Diagnostics confirmed that the page's `Error.prepareStackTrace` is called with an inner-realm array of more than one frame. No frame's `getThis`/`getFunction` returns an outer-realm object. The global's prototype chain is inner-realm (`instanceof Object`). `arguments.callee.caller` is the inner wrapper function.

Other behaviour:
- Microtasks (`Promise.then`) never run before the verdict: the status change was not seen, so this fails.
- An infinite loop in a click handler fails with a timeout.
- Under `--permission`, `child_process`, `fs` write and `Worker` all return `ERR_ACCESS_DENIED`.
- Verdict forgery: **forge_toJSON → pass** and **forge_getter → pass** (I-2).

### code.tests (`code.mjs`)

| Probe | Result |
|---|---|
| Honest suite | pass |
| Wrong implementation | fail `CODE_REGRESSION` |
| Synchronous `process.exit(0)` during test 2, after test 1 passed | fail `CODE_TESTS_FILE_LEVEL_ONLY` |
| Raw TAP `ok` lines written to fd 1 from the snapshot, wrong implementation | fail (rendered as a comment by the runner; real `not ok` lines remain) |
| **v8-protocol forge, then `exit(0)` at import, wrong implementation (P-A2)** | **pass** |
| **`assert.equal` monkeypatched from the snapshot module, wrong implementation (P-A3)** | **pass** |
| Skip-only suite | pass (M-1) |
| Failing `todo` test | fail |

### Ordering and existing tests

- (c): `executionOrder` and the code.tests → code.boundary test reviewed; correct and stable, and results stay in request order.
- `node --test checks.test.mjs`: 15/15 pass, re-run by the reviewer.

## Adjudication of the implementer's concerns

- **flate2 optional dependency:** accept (M-2).
- **node:24 bump:** accept (M-3).
- **ASCII85/LZW-wrapped Flate not pre-inflated, with the text cap as backstop:** **reject.** The text cap is not a memory backstop, and those filters are only one of six bypasses (C-1). Refuse non-Flate filters and encryption instead of skipping them.

## ⚠️ Could not verify

- No Rust code was run: no cargo in this review. The C-1 bypasses come from reading lopdf 0.42.0 / pdf-extract 0.12.1 source, not from running crafted PDFs. Bypass 1 is plain from the code: lopdf falls back to raw deflate when the header is invalid, and the pre-scan skips such streams.
- Node 22 TAP and permission behaviour was not run.
- `Dockerfile.checker` was not built.
- Linux-only paths were not run: `/proc/<pid>/fd` writes and `ptrace_scope`. The probes ran on Windows.
- sample-code vitest and tsc were not re-run.
