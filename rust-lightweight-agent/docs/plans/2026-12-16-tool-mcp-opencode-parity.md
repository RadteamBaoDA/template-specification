# Tool Quality + MCP Client: opencode Parity — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring the built-in coding tools (read/edit/write/grep/find/bash) and the MCP client of `rust-lightweight-agent` to opencode v1.18.27 behaviour, while keeping the binary thin and the runtime responsive.

**Architecture:** Keep the existing `ToolRegistry` dispatch and pi-compatible tool parameter names. Move all synchronous file tools off the `current_thread` runtime with `spawn_blocking` plus cooperative cancellation. Add one shared output-truncation + spill helper used by every tool. Replace the blocking stdio MCP transport with an async reader-task / pending-map transport, connect servers concurrently after construction (never before WSS auth), and map MCP results to real content blocks.

**Tech Stack:** Rust 2024, tokio (`current_thread`), `regex`, `serde_json`, `sha2` (all present); **new:** `ignore 0.4` (+ `globset 0.4`, already its transitive dep); tokio feature `process`.

**Spec:** No separate spec document. Requirements = the Parity Table below + opencode source at tag `v1.18.27`, commit `4b7e19e` (`packages/opencode/src/tool/*`, `packages/opencode/src/mcp/*`, `packages/opencode/src/session/tools.ts`). Reference clone (ephemeral): `git clone --depth 1 --branch v1.18.27 https://github.com/sst/opencode.git`. Read-only reference; never copy code. Review findings that motivated this plan: session of 2026-12-16 (tool reviewer items 1–13, 15–19; security items 2, 4, 5, 12; loop item 16).

## Parity Table (normative values)

| Area | Value | opencode ref |
|---|---|---|
| Output cap (all tools) | 2000 lines / 51 200 bytes, whole lines | `tool/truncate.ts:12-13` |
| Head truncation text | `{preview}\n\n...{removed} {lines\|bytes} truncated...\n\n{hint}` | `truncate.ts:132-135` |
| Hint | `The tool call succeeded but the output was truncated. Full output saved to: {file}\nUse grep to search the full content or read with offset/limit to view specific sections.` | `truncate.ts:127-129` |
| read default limit / line cap | 2000 lines / 2000 chars + `... (line truncated to 2000 chars)` | `tool/read.ts:13-18` |
| read binary sniff | first 4096 bytes: any NUL, or >30% bytes `<9` or `14..=31`; plus extension denylist | `read.ts:182-227` |
| read images | png, jpeg, gif, webp by magic bytes; **cap 5 MiB (author's call: opencode has none, Anthropic rejects >5 MiB)** | `read.ts:19,303-325` |
| edit replacers (subset) | Simple → LineTrimmed → WhitespaceNormalized → IndentationFlexible → TrimmedBoundary | `tool/edit.ts:694-704` |
| edit size guard | refuse if matched span lines ≥ `max(old+3, old*2)` or (multi-line old) trimmed chars > `max(len+500, len*4)` | `edit.ts:731-737` |
| grep | 100 matches, line cap 2000 chars, includes hidden, excludes `.git`, gitignore on | `tool/grep.ts:149`, `core/ripgrep.ts:221-230` |
| find (glob) | 100 results, hidden excluded, gitignore on, excludes `.git` | `tool/glob.ts:49`, `ripgrep.ts:155-167` |
| bash | default timeout 120 s, **max 600 s (author's call; opencode none)**, `workdir` param, tail output, spill file after 50 KB | `tool/shell.ts:347,439-523` |
| MCP connect timeout | `timeout ?? 30 000 ms`, all servers in parallel | `mcp/index.ts:226,505-529` |
| MCP request timeout | `timeout ?? 60 000 ms` | `mcp/index.ts:661-664` |
| MCP protocol | request `2025-11-25`; accept `2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05` | SDK 1.29 (unverified exact constant) |
| MCP list pagination | cursor loop, ≤1000 pages, repeated cursor = error | `mcp/catalog.ts:12,18-36` |
| MCP server→client | `ping` → `{}`; `roots/list` → `[{uri:"file://<root>"}]`; others → `-32601` | `mcp/index.ts:77-79` |
| MCP `isError` | text parts joined `"\n\n"` or `MCP tool returned an error` → tool error | `catalog.ts:68-74` |
| MCP HTTP session | 404 with session id → clear, re-initialize, retry once | sdk patch 145-203 |

## Global Constraints

- New dependencies: only `ignore = "0.4"` and `globset = "0.4"`. Tokio gains feature `"process"`. Nothing else.
- Release binary (`cargo build --release --locked`) must stay ≤ **12 215 808 bytes** (baseline 10 642 944 + 1.5 MiB).
- Model-facing parameter names stay pi-compatible: `read{path,offset,limit}`, `edit{path,edits[{oldText,newText}]}`, `write{path,content}`, `grep{pattern,path,glob,ignoreCase,literal,context,limit}`, `find{pattern,path,limit}`, `bash{command,timeout}` (seconds). Only **additive** params: `edits[].replaceAll`, `bash.workdir`. (author's call: keeps mock-ui, RPC clients and loop traces working)
- `cargo test --release --locked --test trace_manifest` must stay 14/14.
- Output paths shown to the model stay workspace-relative POSIX (`WorkspaceRoot::rel_posix`), not absolute (author's call: fewer tokens).
- Tests must pass on Windows (Git Bash for `bash`) and Linux.
- Commit messages: `feat(tools): …`, `feat(mcp): …`, `refactor(tools): …`, `test: …`; end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Commit only after the owner approves this plan.

## Review Focus

1. **CRLF + BOM file edited through a fuzzy replacer** — every byte outside the matched span must be unchanged (today the whole file is normalized). Test: Task 5 `edit_fuzzy_preserves_untouched_bytes`.
2. **Binary or non-UTF-8 file hit by read/grep** — no panic, no garbage in context: read returns `Cannot read binary file: X`, Latin-1 text reads lossily, grep skips binaries. Tests: Task 3 `read_rejects_binary_and_reads_latin1`, Task 7 `grep_skips_binary_and_git_dir`.
3. **Command printing 10 MB** — memory bounded, model gets the tail, spill file holds all bytes. Test: Task 8 `bash_huge_output_bounded_and_spilled`.
4. **MCP server dies mid-call** — pending call fails within 100 ms, later calls fail immediately, no deadlock. Test: Task 10 `stdio_server_exit_fails_pending_fast`.
5. **Symlink inside the workspace pointing outside** — grep/find do not follow it. Test: Task 7 `grep_does_not_follow_symlink_outside_workspace` (`#[cfg(unix)]`).

## File Structure

| File | Change | Responsibility |
|---|---|---|
| `src/tools/truncate.rs` | Create | Shared head/tail truncation + spill file + hint text |
| `src/tools/file_times.rs` | Create | Read-before-edit / stale-file guard |
| `src/mcp_stdio.rs` | Create | Async newline-JSON-RPC stdio transport (reader task, pending map, timeouts, cancel) |
| `src/tools/mod.rs` | Modify | `spawn_blocking` dispatch, guard wiring, tool-name repair, truncation of MCP results |
| `src/tools/read.rs` | Rewrite body | opencode read semantics |
| `src/agent/diff.rs`, `src/tools/edit.rs` | Rewrite matcher | Replacer chain, splice into original, `replaceAll`, diff to model |
| `src/tools/grep.rs`, `src/tools/find.rs` | Rewrite walker | `ignore::WalkBuilder` |
| `src/tools/path.rs`, `src/agent/skills.rs` | Delete code | Remove hand-rolled `GitIgnore`/`glob_matches` and the copy in skills |
| `src/tools/shell.rs` | Modify | Timeouts, workdir, bounded tail + spill, non-hanging join, env scrub |
| `src/mcp_client.rs` | Modify | Async connect, config fields, protocol negotiation, HTTP 404 re-init, pagination, naming, result mapping, list_changed |
| `src/harness.rs`, `src/cli.rs`, `src/wss_stream.rs` | Modify | `Harness::connect_mcp()` after construction / after WSS auth |
| `src/agent/prompt.rs`, `src/provider.rs` | Modify | Ordered sections, env section, coding rules |
| `tests/tool_parity.rs`, `tests/mcp_parity.rs` | Create | New tests for this plan |

---

### Task 1: Run file tools off the runtime, with cancellation

**Files:**
- Modify: `src/tools/mod.rs:445-500` (`execute_with_progress`)
- Modify: `src/tools/grep.rs:59`, `src/tools/find.rs` (`execute` signature)
- Test: `tests/tool_parity.rs` (create)

**Interfaces:**
- Produces: `grep::execute(workspace: &WorkspaceRoot, args: &Fields, cancel: &CancellationToken) -> Result<AgentToolResult, String>`; same for `find::execute`. Both return `Err("Operation aborted".into())` when `cancel.is_cancelled()` is observed (check once per file/dir entry).
- `read`, `edit`, `write`, `ls`, `grep`, `find` run inside `tokio::task::spawn_blocking` with cloned `WorkspaceRoot`/`Fields`/`CancellationToken`. `edit`/`write` keep `FileMutationQueue` around the blocking call.

- [ ] **Step 1: Write the failing test** `file_tools_run_off_runtime_and_cancel` in `tests/tool_parity.rs`, `#[tokio::test(flavor = "current_thread")]`: build a temp workspace with 20 000 small files across 200 dirs; build `ToolRegistry::coding(ws, &[], false)`; spawn a task that sleeps 20 ms then cancels the token; call `registry.execute(grep{pattern:"no-such-token-xyz"}, &cancel)`. Assert result is `Err("Operation aborted")` and elapsed < 2 s. (On a `current_thread` runtime the canceller can only run if grep is off-thread.)
- [ ] **Step 2: Run** `cargo test --test tool_parity file_tools_run_off_runtime_and_cancel` — Expected: FAIL (grep returns `Ok` / runs to completion).
- [ ] **Step 3: Implement** the signatures above and the `spawn_blocking` dispatch. Map `JoinError` to `Err(format!("Tool task failed: {e}"))`.
- [ ] **Step 4: Run** the test and `cargo test --test code_tools --test tool_execution --test harness_e2e` — Expected: all PASS.
- [ ] **Step 5: Commit** `refactor(tools): run file tools on blocking pool with cancellation`.

### Task 2: Shared output truncation and spill

**Files:**
- Create: `src/tools/truncate.rs`; register in `src/tools/mod.rs`
- Modify: `src/harness.rs:332` (add spill dir to read roots)
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Produces:
  - `pub enum Keep { Head, Tail }`
  - `pub struct Truncated { pub text: String, pub truncated: bool, pub spilled: Option<PathBuf> }`
  - `pub fn truncate_output(text: &str, keep: Keep, spill_dir: &Path) -> Truncated` — limits from Parity Table (reuse `agent::text::{DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES}`); head format + hint exactly as Parity Table; tail format `...output truncated...\n\nFull output saved to: {file}\n\n{tail}`. Spill file name `tool_{unix_ms}_{counter}` where counter is a process-global `AtomicU64`. If the spill write fails, the hint says `Full output could not be saved: {err}`.
  - `pub fn spill_dir(env: &ShellSessionEnv) -> PathBuf` = `env.output_dir` or `std::env::temp_dir().join("rla-tool-output")`.
- The spill dir is added to `WorkspaceRoot::with_read_roots` so `read` can open spilled files in jail mode.

- [ ] **Step 1: Write failing tests** `truncate_head_spills_and_hints` (3000 lines → `truncated`, text ends with the hint, `spilled` file contains all 3000 lines, text has ≤ 2000 content lines), `truncate_tail_keeps_last_lines` (3000 numbered lines, `Keep::Tail` → text contains `line 2999`, not `line 0\n`), `truncate_noop_under_limits` (10 lines → identical text, `spilled == None`).
- [ ] **Step 2: Run** `cargo test --test tool_parity truncate_` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `truncate.rs` and the read-root wiring.
- [ ] **Step 4: Run** tests — Expected: PASS.
- [ ] **Step 5: Commit** `feat(tools): shared output truncation with spill file`.

### Task 3: read — opencode semantics

**Files:**
- Modify: `src/tools/read.rs` (schema descriptions, `execute`)
- Modify: existing assertions on read output in `tests/code_tools.rs`
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Consumes: none new. Params unchanged; `offset` 0 or missing → 1; `limit` default 2000.
- Produces output text formats (exact):
  - File: `<path>{rel}</path>\n<type>file</type>\n<content>\n{n}: {line}\n…` then one footer: `(Output capped at 50 KB. Showing lines {a}-{b}. Use offset={b+1} to continue.)` | `(Showing lines {a}-{b} of {N}. Use offset={b+1} to continue.)` | `(End of file - total {N} lines)`, then `\n</content>`.
  - Offset past end: `Err("Offset {o} is out of range for this file ({N} lines)")`.
  - Directory: `<path>{rel}</path>\n<type>directory</type>\n<entries>\n{name}[/]\n…\n({M} entries)\n</entries>` (or `(Showing {k} of {M} entries. Use 'offset' parameter to read beyond entry {k})`); sorted by name, dirs get `/`.
  - Missing: `Err("File not found: {rel}")` plus `\n\nDid you mean one of these?\n{sibling}` for up to 3 case-insensitive substring matches in the parent dir.
  - Binary: `Err("Cannot read binary file: {rel}")`. Image over 5 MiB: `Err("Image too large: {bytes} bytes (max 5242880)")`. BMP and other non-supported images → binary error.
- Text is streamed with `BufReader` (stop after `offset+limit` lines or 50 KB), decoded with `String::from_utf8_lossy` per line.

- [ ] **Step 1: Write failing tests:** `read_numbers_lines_and_paginates` (5-line file, `offset:2, limit:2` → contains `2: b\n3: c` and `(Showing lines 2-3 of 5. Use offset=4 to continue.)`), `read_caps_bytes_with_continue_hint` (3000 lines × 40 chars → footer starts `(Output capped at 50 KB.`), `read_rejects_binary_and_reads_latin1` (file with NUL → binary error; bytes `b"caf\xe9\n"` → `Ok`, contains `1: caf`), `read_lists_directory`, `read_missing_suggests_siblings` (`Readme.MD` exists, read `readme` → message contains `Readme.MD`), `read_image_cap_and_bmp_rejected`.
- [ ] **Step 2: Run** `cargo test --test tool_parity read_` — Expected: FAIL.
- [ ] **Step 3: Implement** in `read.rs`; set `details.truncated` so the registry does not truncate again.
- [ ] **Step 4: Run** `cargo test --test tool_parity read_ && cargo test --test code_tools` (update old read-format assertions to the new format in the same commit) — Expected: PASS.
- [ ] **Step 5: Commit** `feat(tools): read with line numbers, pagination hints, binary sniffing`.

### Task 4: Read-before-edit and stale-file guard

**Files:**
- Create: `src/tools/file_times.rs`
- Modify: `src/tools/mod.rs` (`ToolRegistry` field + record/check), `src/harness.rs:1557` (subagent registry shares the same `Arc`)
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Produces: `#[derive(Clone, Default)] pub struct FileTimes(Arc<Mutex<HashMap<PathBuf, (SystemTime, u64)>>>)` with `pub fn record(&self, path: &Path)` (stores current mtime+len; ignores errors) and `pub fn check(&self, path: &Path, rel: &str) -> Result<(), String>`.
- Errors (exact): `You must read {rel} before editing it. Use the read tool first.` and `{rel} has been modified since it was last read. Read it again before editing.`
- Registry: `record` after successful `read` (files only), `write`, `edit`. `check` before `edit`, and before `write` **only if the target exists**.
- Also removes the now-false claim mismatch: tool descriptions for edit/write say the file must be read first.

- [ ] **Step 1: Write failing tests:** `edit_requires_prior_read`, `edit_refuses_after_external_change` (read, then `fs::write` new content with different length, edit → stale error), `write_new_file_needs_no_read`, `write_existing_requires_read`, `edit_after_own_edit_needs_no_reread` (two consecutive edits succeed).
- [ ] **Step 2: Run** `cargo test --test tool_parity -- edit_requires edit_refuses write_ edit_after` — Expected: FAIL.
- [ ] **Step 3: Implement** `file_times.rs` and registry wiring.
- [ ] **Step 4: Run** the tests plus `cargo test --test code_tools --test harness_e2e` (add a `read` before edits in existing tests where needed) — Expected: PASS.
- [ ] **Step 5: Commit** `feat(tools): read-before-edit and stale-file guard`.

### Task 5: edit — replacer chain, byte-exact splice, replaceAll

**Files:**
- Modify: `src/agent/diff.rs:41-157` (`apply_edits_to_original_content`), `src/tools/edit.rs` (schema + output)
- Keep: `src/agent/text.rs` UTF-16 helpers (still used by `src/artifact.rs`); `diff.rs` stops using them.
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Produces: `pub struct EditOp { pub old_text: String, pub new_text: String, pub replace_all: bool }`; `apply_edits_to_original_content(raw: &str, edits: &[EditOp]) -> Result<AppliedEdit, String>` (same name and `AppliedEdit` type as today).
- Algorithm (the part signatures do not fix):
  1. Strip BOM (keep flag). Line ending = CRLF if body contains `"\r\n"`, else LF. Convert each `old_text`/`new_text` from LF to that ending.
  2. For each edit, try replacers in order. Each yields candidate substrings **of the body** (original bytes): Simple (exact), LineTrimmed (line-wise `trim()` equality, yields the original span), WhitespaceNormalized (`\s+` → single space comparison), IndentationFlexible (compare after removing minimum common indent), TrimmedBoundary (`old.trim()`).
  3. For a candidate: collect occurrences. `replace_all` → all of them; else accept only if exactly one occurrence, otherwise try next candidate. Apply the size guard (Parity Table) to each span.
  4. All edits are matched against the original body. Overlapping spans → `Err("edits[{i}] and edits[{j}] overlap. Merge them into one edit.")`.
  5. Splice replacements in reverse order into the body; prepend BOM if it was present. No other bytes change.
- Errors (exact; prefix `edits[{i}]: ` when `edits.len() > 1`): `Could not find oldText in the file. It must match exactly, including whitespace, indentation, and line endings.` / `Found multiple matches for oldText. Provide more surrounding context to make the match unique, or set replaceAll.` / `No changes to apply: oldText and newText are identical.` / `oldText cannot be empty when editing an existing file. Use write for a full-file replacement.` / `Refusing replacement because the matched span is much larger than oldText. Provide a more precise oldText.`
- Model output: `Edit applied successfully.` + `\n\n` + unified diff (3 context lines) cut to 60 lines with `... ({n} more diff lines)`; full diff stays in `details.diff`.
- Schema: `edits.items.properties.replaceAll: {type: boolean, description: "Replace every occurrence of oldText (default false)"}`.

- [ ] **Step 1: Write failing tests:** `edit_exact_unique`, `edit_ambiguous_errors_multiple_matches`, `edit_replace_all` (3 occurrences replaced), `edit_fuzzy_preserves_untouched_bytes` (Review Focus 1: file = BOM + CRLF lines, one line with trailing spaces, another with `“smart”` quotes and NBSP; edit a different line through the LineTrimmed path; assert BOM kept, `\r\n` count unchanged, trailing spaces and smart quotes byte-identical), `edit_indentation_flexible`, `edit_size_guard_refuses_huge_span`, `edit_overlapping_edits_rejected`, `edit_output_contains_diff`.
- [ ] **Step 2: Run** `cargo test --test tool_parity edit_` — Expected: FAIL (fuzzy test fails on today's whole-file normalization).
- [ ] **Step 3: Implement** in `diff.rs` / `edit.rs`.
- [ ] **Step 4: Run** `cargo test --test tool_parity edit_ && cargo test --test code_tools --test skills_instructions` — Expected: PASS.
- [ ] **Step 5: Commit** `fix(tools): edit splices original bytes via replacer chain; add replaceAll`.

### Task 6: Diff without quadratic memory

**Files:**
- Modify: `src/agent/diff.rs:158-...` (`build_unified_diff`)
- Test: `tests/tool_parity.rs`

**Interfaces:**
- `build_unified_diff` signature unchanged. Trim common prefix and suffix lines first; run LCS only on the middle and only if `mid_old * mid_new <= 4_000_000`; otherwise emit one hunk that removes the old middle and adds the new middle.

- [ ] **Step 1: Write failing test** `diff_large_file_single_change_fast`: 50 000-line file, change line 25 000; diff completes in < 2 s and contains `-line 25000` and `+changed`.
- [ ] **Step 2: Run** `cargo test --release --test tool_parity diff_large` — Expected: FAIL (OOM or timeout).
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** the test + `cargo test --test code_tools` — Expected: PASS.
- [ ] **Step 5: Commit** `perf(tools): trim common prefix/suffix before diff LCS`.

### Task 7: grep/find on the `ignore` crate; delete hand-rolled matchers

**Files:**
- Modify: `Cargo.toml` (add `ignore = "0.4"`, `globset = "0.4"`), `src/tools/grep.rs`, `src/tools/find.rs`
- Delete: `GitIgnore`, `glob_matches`, `rel_path_fallback` from `src/tools/path.rs:177-355`; duplicate matcher in `src/agent/skills.rs:644-759` (switch skills to `globset`/`ignore::gitignore`)
- Modify: grep/find assertions in `tests/code_tools.rs`
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Walk: `ignore::WalkBuilder::new(resolved_path)` with `.git_ignore(true).git_exclude(true).parents(true).follow_links(false).sort_by_file_name(Ord::cmp)`, `.hidden(false)` for grep (include dotfiles) and `.hidden(true)` for find; always skip any `.git` dir; `glob` param via `ignore::overrides::OverrideBuilder`. Check `cancel` per entry (Task 1).
- grep: skip files > 10 MiB (author's call) and files with a NUL in the first 8 KiB; read with lossy UTF-8; regex per line; stop at `limit` (default 100, max 1000). Output (exact):
  `Found {n} matches{ (more matches available)}` then for each file `\n{rel}:` and lines `  Line {n}: {text}` (match) / `  Line {n}- {text}` (context); line cap 2000 chars + `...`; none → `No files found`; at limit append `\n(Results truncated. Consider using a more specific path or pattern.)`.
- find: default limit 100; output one rel path per line; `No files found`; at limit append `\n(Results are truncated: showing first {limit} results. Consider using a more specific path or pattern.)`.

- [ ] **Step 1: Write failing tests:** `grep_respects_root_gitignore_from_subdir` (root `.gitignore` has `gen/`; grep with `path:"src"` must not report `src/gen/x.rs`), `grep_skips_binary_and_git_dir`, `grep_stops_at_limit_with_notice`, `grep_includes_hidden_files` (`.env.example` matched), `find_respects_gitignore_and_limit`, `#[cfg(unix)] grep_does_not_follow_symlink_outside_workspace` (Review Focus 5).
- [ ] **Step 2: Run** `cargo test --test tool_parity -- grep_ find_` — Expected: FAIL.
- [ ] **Step 3: Implement**; delete the dead matcher code; update `skills.rs` to `globset`.
- [ ] **Step 4: Run** `cargo test --release --no-fail-fast` — Expected: all PASS (old format assertions updated in `code_tools.rs`).
- [ ] **Step 5: Benchmark** `node benchmarks/run-benchmark.mjs --skip-write` — Expected: W4 median ≤ 25 ms (baseline 20.66 ms + 20%).
- [ ] **Step 6: Commit** `feat(tools): gitignore-correct grep/find via ignore crate; drop duplicate matchers`.

### Task 8: bash — timeouts, workdir, bounded output, no hang, env scrub

**Files:**
- Modify: `src/tools/shell.rs` (schema, description, `execute_with_progress`, reader/buffer code at `:251-343`, kill at `:759`)
- Modify: `src/cli.rs` (flag `--shell-env <NAME>`, repeatable) and `HarnessConfig` (`shell_env_passthrough: Vec<String>`)
- Test: `tests/tool_parity.rs`

**Interfaces:**
- Produces: `pub fn scrubbed_env(passthrough: &[String]) -> Vec<(OsString, OsString)>` in `shell.rs` — process env minus names matching `(?i)(KEY|SECRET|TOKEN|PASSWORD|PASSWD|CREDENTIAL)` unless listed in `passthrough`. Used by Task 10. Child command: `env_clear()` then `envs(scrubbed_env(..))` then existing `AGENT_*` vars.
- Params: `timeout` seconds, default 120, valid 1..=600 else `Err("timeout must be between 1 and 600 seconds")`; `workdir?: string` resolved via `WorkspaceRoot::resolve_existing`, must be a directory.
- Output: keep a tail ring of `2 * DEFAULT_MAX_BYTES`; once total output > `DEFAULT_MAX_BYTES`, write everything so far to a spill file (Task 2 `spill_dir`) and append further output there. Final text = `truncate_output(ring, Keep::Tail, ..)` semantics with that spill file; empty → `(no output)`; then `\n\nExit code: {code}` (author's call, opencode puts it in metadata only); timeout → `\n\n<shell_metadata>\nshell tool terminated command after exceeding timeout {secs} s. If this command is expected to take longer and is not waiting for interactive input, retry with a larger timeout value.\n</shell_metadata>`; abort → `User aborted the command`.
- After the leader exits: wait at most 2 s for the reader threads (`recv_timeout`), then detach them and return. Background children are not killed on normal exit; on timeout/abort kill the process group (Unix `process_group(0)` + `kill -TERM -- -{pgid}`, then `-KILL` after 3 s; Windows `taskkill /T /F /PID {pid}`).
- Progress ticks send only bytes appended since the previous tick.
- Description states: OS and shell, use `workdir` instead of `cd`, do not use bash for reading/searching/editing files (name the tools), chain with `&&`, default/max timeout.

- [ ] **Step 1: Write failing tests:** `bash_timeout_reports_metadata` (`sleep 5`, `timeout:1` → returns < 4 s, contains `<shell_metadata>`), `bash_rejects_timeout_over_max`, `bash_huge_output_bounded_and_spilled` (Review Focus 3: `head -c 10000000 /dev/zero | tr '\0' x` → text ≤ 52 000 bytes, spill file length 10 000 000), `bash_background_child_does_not_hang` (`sleep 30 & echo done` → returns < 5 s with `done`), `bash_scrubs_secret_env` (set `RLA_TEST_API_KEY=s3cret` in the test process with `unsafe { std::env::set_var }`; `echo "[$RLA_TEST_API_KEY]"` → `[]`; with passthrough → `[s3cret]`), `bash_workdir_param`.
- [ ] **Step 2: Run** `cargo test --test tool_parity bash_` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --test tool_parity bash_ && cargo test --test code_tools --test cli_wss_e2e` — Expected: PASS (the known-flaky `cli_rpc_mode_commands_and_streaming` race is out of scope; rerun once if it fails).
- [ ] **Step 5: Commit** `feat(tools): bash default timeout, workdir, bounded tail output, env scrub`.

### Task 9: Tool-call repair and system prompt order

**Files:**
- Modify: `src/tools/mod.rs` (`validate_arguments`, unknown-tool path in `execute_with_progress`, remove duplicated MCP description at `:188`)
- Modify: `src/harness.rs:428,862` (store `sections` as JSON array `[[name, text], …]`), `src/provider.rs:1519-1531` (read the array in order)
- Modify: `src/agent/prompt.rs:274-345` (new `env` section after `preamble`; coding rules in the default preamble; drop `Additional tools may be available.`)
- Test: `tests/tool_parity.rs`; update prompt assertions in `tests/skills_instructions.rs`

**Interfaces:**
- Unknown tool: if `name.to_lowercase()` equals a registered tool, execute that tool; else `Err("Tool {name} not found. Available tools: {comma list}")`.
- Invalid arguments: `Err("The {tool} tool was called with invalid arguments: {detail}.\nPlease rewrite the input so it satisfies the expected schema.")`.
- `env` section text: `Working directory: {root}\nPlatform: {std::env::consts::OS}\nShell: {bash|powershell}\nGit repository: {yes|no}` — no date (prompt-cache stability).
- Coding rules (≤ 12 lines, author's call): read before edit; prefer edit over write for existing files; use grep/find/read instead of bash for search and reading; make independent tool calls in parallel; keep changes minimal; run relevant tests after changes; never commit, push or revert user changes unless asked.

- [ ] **Step 1: Write failing tests:** `system_prompt_sections_keep_build_order` (rendered text: preamble before env before tools before skills), `unknown_tool_case_insensitive_repair` (`Read` executes `read`), `invalid_args_message_format`.
- [ ] **Step 2: Run** `cargo test --test tool_parity -- system_prompt unknown_tool invalid_args` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --release --no-fail-fast` — Expected: PASS, `trace_manifest` 14/14.
- [ ] **Step 5: Commit** `feat(prompt): ordered system sections, env block, tool-call repair`.

### Task 10: Async stdio MCP transport

**Files:**
- Modify: `Cargo.toml` (tokio feature `"process"`)
- Create: `src/mcp_stdio.rs`; register in `src/lib.rs`
- Modify: `src/mcp_client.rs` — replace `StdioConn`, `rpc_roundtrip_sync`, `rpc_notify_sync` and the `spawn_blocking` path (`:760-775`, `:936-1050`)
- Test: `tests/mcp_parity.rs` (create)

**Interfaces:**
- Produces:
  - `pub struct ClientCtx { pub server: String, pub root_uri: String, pub notif_tx: broadcast::Sender<McpServerNotification>, pub tools_changed: Arc<AtomicBool> }`
  - `pub struct StdioRpc` with:
    - `pub fn spawn(command: &str, args: &[String], env: &BTreeMap<String,String>, cwd: &Path, passthrough: &[String], ctx: ClientCtx) -> Result<Self, String>` — `tokio::process::Command`, `env_clear()` + `scrubbed_env(passthrough)` (Task 8) + config `env`, `kill_on_drop(true)`, stderr drained into an 8 KiB ring.
    - `pub fn from_io<R, W>(reader: R, writer: W, ctx: ClientCtx) -> Self where R: AsyncRead + Unpin + Send + 'static, W: AsyncWrite + Unpin + Send + 'static` (used by `spawn` and tests).
    - `pub async fn request(&self, method: &str, params: Value, timeout: Duration, cancel: &CancellationToken) -> Result<Value, String>`
    - `pub async fn notify(&self, method: &str, params: Value) -> Result<(), String>`
    - `pub fn is_closed(&self) -> bool`, `pub fn stderr_tail(&self) -> String`
- Behaviour: one writer task fed by a bounded `mpsc` (64); one reader task parsing newline-delimited JSON. Lines that are not JSON are skipped (pushed to diagnostics). Line longer than 16 MiB → close connection. Responses go to `pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value,String>>>>`. Server requests: `ping` → `{}`, `roots/list` → `{"roots":[{"uri": root_uri, "name":"workspace"}]}`, others → error `-32601 Method not found`. `notifications/tools/list_changed` → `tools_changed.store(true)`; other notifications → `notif_tx`. EOF → mark closed, fail all pending with `MCP server {name} closed the connection{": " + stderr tail if non-empty}`; later requests fail immediately with the same message.
- Timeout → remove pending, send `notifications/cancelled {requestId, reason:"timeout"}`, `Err("MCP request {method} to {server} timed out after {ms} ms")`. Cancel → same notification with `reason:"aborted"`, `Err("Operation aborted")`.

- [ ] **Step 1: Write failing tests** (fake server = task on the other end of `tokio::io::duplex`): `stdio_concurrent_requests_dispatch_by_id` (server answers 2 requests in reverse order), `stdio_answers_ping_and_roots_list`, `stdio_request_timeout_sends_cancelled`, `stdio_server_exit_fails_pending_fast` (Review Focus 4: server drops its end mid-request → `Err` within 100 ms; next request `Err` immediately), `stdio_skips_non_json_lines`, `stdio_tools_list_changed_sets_flag`.
- [ ] **Step 2: Run** `cargo test --test mcp_parity stdio_` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `mcp_stdio.rs`; route `McpManager` stdio calls through it; delete the sync stdio code.
- [ ] **Step 4: Run** `cargo test --test mcp_parity && cargo test --test code_tools --test interactions_permissions` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): async stdio transport with timeouts, cancel, ping/roots`.

### Task 11: MCP lifecycle — concurrent connect after construction, config fields

**Files:**
- Modify: `src/mcp_client.rs` (`McpServerConfig`, `McpServerStatus`, `parse_mcp_servers_str`, replace `connect_sync`)
- Modify: `src/harness.rs:356-380` (stop connecting in `Harness::new`; add `connect_mcp`)
- Modify: call sites `src/cli.rs:212,266,1292,1437`; `src/wss_stream.rs:272-279` (build provider + harness inside the per-connection task **after** a successful handshake; a build failure closes that connection only), `src/wss_stream.rs:901,1211,1322`
- Test: `tests/mcp_parity.rs`, `tests/cli_wss_e2e.rs`

**Interfaces:**
- `McpServerConfig` adds `#[serde(default)] timeout: Option<u64>` (ms; connect timeout `timeout.unwrap_or(30_000)`, request timeout `timeout.unwrap_or(60_000)`), `#[serde(default = "default_true")] enabled: bool` (`fn default_true() -> bool { true }`), `#[serde(default)] cwd: Option<PathBuf>` (stdio only, relative to workspace).
- `parse_mcp_servers_str` also accepts opencode shape `{"mcp": {name: {"type":"local","command":[cmd, args…],"environment":{…},"enabled":…,"timeout":…} | {"type":"remote","url":…,"headers":{…},"enabled":…,"timeout":…}}}` (author's call: lets users paste opencode config).
- `McpServerStatus` adds `status: String` = `"connected" | "failed" | "disabled"` (keep `connected: bool`).
- `pub async fn McpManager::connect(cwd: &Path, configs: &[McpServerConfig], diags: Vec<String>, passthrough: &[String]) -> McpManager` — all enabled servers in parallel (`futures_util::future::join_all`), each `initialize` + list calls wrapped in `tokio::time::timeout(connect_timeout)`; failures become `failed` statuses with the error text. `connect_sync` is deleted.
- `pub async fn Harness::connect_mcp(&mut self) -> Result<(), String>` — no-op if already connected or no configs; connects, `registry.attach_mcp`, stores instructions/diagnostics, calls `rebuild_system_message()`. Bridge mode never calls it.

- [ ] **Step 1: Write failing tests:** `connect_is_concurrent_and_bounded` (two mock HTTP servers delay `initialize` 1.5 s → `connect` returns in < 2.5 s; a third never answers with `timeout: 500` → status `failed`, error contains `timed out`), `disabled_server_not_spawned` (stdio command that would create a marker file, `enabled:false` → no marker, status `disabled`), `opencode_config_shape_parses`, and in `tests/cli_wss_e2e.rs` `wss_does_not_spawn_mcp_before_auth` (workspace `.agent/mcp.json` stdio server = `bash -c "touch spawned.marker; sleep 5"`; open TCP+TLS with a wrong token → handshake rejected; after 1 s marker absent).
- [ ] **Step 2: Run** `cargo test --test mcp_parity -- connect_ disabled_ opencode_ && cargo test --test cli_wss_e2e wss_does_not_spawn` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --release --no-fail-fast` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): concurrent bounded connect after construction and after WSS auth`.

### Task 12: MCP protocol — negotiation, HTTP session recovery, pagination, naming

**Files:**
- Modify: `src/mcp_client.rs` (`connect_one` initialize, `rpc_http_async` `:1114-1255`, list calls, `sanitize_ident` `:924`, tool registration)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- `initialize` params: `protocolVersion: "2025-11-25"`, `capabilities: {"roots": {"listChanged": false}}`, `clientInfo: {"name": "rust-lightweight-agent", "version": env!("CARGO_PKG_VERSION")}`. Server version not in the supported list (Parity Table) → `failed` with `Unsupported MCP protocol version {v}`. Store the negotiated version per server.
- HTTP: send `MCP-Protocol-Version: {negotiated}` on every request after `initialize`; apply request timeout; HTTP 404 while a session id is set → clear it, re-run `initialize` + `notifications/initialized`, retry the request once.
- `async fn list_all(&self, server: &str, method: &str, key: &str) -> Result<Vec<Value>, String>` — cursor loop, max 1000 pages, repeated cursor → `Err("MCP {method} pagination cursor repeated")`; used for `tools/list`, `resources/list`, `resources/templates/list`, `prompts/list`.
- Qualified name stays `mcp__{sanitize(server)}__{sanitize(tool)}` (author's call: existing tests, no clash with built-ins); if longer than 64 chars → first 55 chars + `_` + first 8 hex chars of SHA-256 of the full name. Duplicate qualified name → keep the first, push diagnostic `MCP tool name collision: {name} from {server} ignored`.
- Input schema normalized: `type: "object"`, `properties` defaults to `{}`.

- [ ] **Step 1: Write failing tests** (HTTP mock pattern from `tests/code_tools.rs:530-600`): `initialize_negotiates_and_rejects_unknown_version`, `http_sends_protocol_version_header`, `http_reinitializes_on_404_session`, `tools_list_paginates` (2 pages), `long_tool_names_capped_and_unique` (two 80-char names differing only at the end → both ≤ 64, distinct), `name_collision_reported`.
- [ ] **Step 2: Run** `cargo test --test mcp_parity -- initialize_ http_ tools_list_ long_tool name_collision` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --test mcp_parity && cargo test --test code_tools` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): protocol negotiation, HTTP session recovery, pagination, name caps`.

### Task 13: MCP result mapping and truncation

**Files:**
- Modify: `src/mcp_client.rs:801-841` (`call_tool`), `src/tools/mod.rs` (MCP dispatch)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- `pub async fn call_tool(&self, server: &str, remote_name: &str, arguments: Value, cancel: &CancellationToken, spill_dir: &Path) -> Result<AgentToolResult, String>`
- `fn map_call_result(result: &Value, spill_dir: &Path) -> Result<AgentToolResult, String>`:
  - `isError: true` → `Err(text parts joined "\n\n")`, or `Err("MCP tool returned an error")` if none.
  - `text` → text; `image` with mime png/jpeg/gif/webp and decoded size ≤ 5 MiB → `Block::Image { data, mime_type }`, else note `[Image omitted: {mime}, {bytes} bytes]`; `resource` with `text` → text; `resource` with `blob` → image block under the same rule, else `[Binary MCP resource omitted: {uri} ({mime})]`; `resource_link` → `[Resource link: {name} {uri}]`; `audio` → `[Audio omitted: {mime}]`.
  - `content` empty and `structuredContent` present → `serde_json::to_string(&structuredContent)`.
  - All text joined `"\n\n"` then `truncate_output(.., Keep::Head, spill_dir)` (Task 2); set `details.truncated`.

- [ ] **Step 1: Write failing tests:** `mcp_text_joined_and_truncated_with_spill` (3000-line result), `mcp_image_becomes_image_block`, `mcp_is_error_becomes_tool_error`, `mcp_structured_content_used_when_no_content`, `mcp_resource_blob_non_image_omitted_note`.
- [ ] **Step 2: Run** `cargo test --test mcp_parity mcp_` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --test mcp_parity && cargo test --test code_tools --test harness_e2e` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): map content blocks, structuredContent, isError; truncate output`.

### Task 14: Refresh tools on `notifications/tools/list_changed`

**Files:**
- Modify: `src/mcp_client.rs` (`tools` behind `RwLock`; per-server `tools_changed` flag from Task 10; SSE push path sets the same flag)
- Modify: `src/tools/mod.rs` (`sync_mcp_tools`), `src/harness.rs` (call before each provider request in `HarnessLoopHost::stream`)
- Test: `tests/mcp_parity.rs`

**Interfaces:**
- `pub async fn McpManager::refresh_changed_tools(&self) -> bool` — re-lists (via `list_all`) every server whose flag is set, clears the flag, returns `true` if any list changed.
- `pub async fn McpManager::connect_io<R, W>(name: &str, reader: R, writer: W, cwd: &Path) -> McpManager` — test constructor over `StdioRpc::from_io` (same bounds as Task 10).
- `pub fn ToolRegistry::sync_mcp_tools(&mut self)` — rebuilds the `ToolOrigin::Mcp` entries from the manager, keeping deferred/active state for names that still exist.

- [ ] **Step 1: Write failing test** `list_changed_adds_new_tool_next_turn`: fake server first lists `[a]`; registry has `mcp__fake__a`; server sends `notifications/tools/list_changed` and now lists `[a, b]`; after `refresh_changed_tools().await` + `sync_mcp_tools()` the registry has `mcp__fake__b`.
- [ ] **Step 2: Run** `cargo test --test mcp_parity list_changed` — Expected: FAIL.
- [ ] **Step 3: Implement**.
- [ ] **Step 4: Run** `cargo test --release --no-fail-fast` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(mcp): refresh tools on list_changed between turns`.

### Task 15: Verification and docs

**Files:**
- Modify: `README.md` (tool limits table, `--shell-env`, MCP config fields incl. opencode shape), `ARCHITECTURE.md` (new modules), `benchmarks/BENCHMARK.md` (re-run numbers)

- [ ] **Step 1: Run** `cargo clippy --release --all-targets -- -D warnings` — Expected: no warnings.
- [ ] **Step 2: Run** `cargo test --release --locked --no-fail-fast` — Expected: all PASS; `trace_manifest` 14/14.
- [ ] **Step 3: Run** `cargo build --release --locked` and check size — Expected: `target/release/rust-lightweight-agent(.exe)` ≤ 12 215 808 bytes.
- [ ] **Step 4: Run** `node benchmarks/run-benchmark.mjs` — Expected: W3 and W4 medians within +20% of the README values; record new numbers.
- [ ] **Step 5: Update** docs with the Parity Table limits and new flags/config.
- [ ] **Step 6: Commit** `docs: tool and MCP parity limits, benchmarks`.

---

## Out of scope (separate plans)

- Provider layer: retries/`Retry-After`/idle timeouts, Anthropic thinking signatures, history loss on `Err`, mid-run compaction, crash-safe sessions, the `agent_end` / `get_state` race.
- Remote security: default `bypass` + auto-trust, `set_model` `base_url`, WSS connection limits/timeouts, dangling-symlink write escape, session path confinement.
- opencode features deliberately deferred: LSP diagnostics after edit (needs language servers in the sandbox image), `apply_patch` for GPT models, MCP OAuth browser flow (use `headers.Authorization`), MCP progress-token timeout reset, tree-sitter bash permission patterns, doom-loop detection, spill-file 7-day cleanup.

## Decisions on former open points (owner delegated, 2026-12-16)

- **D-1 (was Q-1):** LSP diagnostics stay out of this plan; separate optional feature later (needs language servers in the sandbox image, conflicts with thin goal).
- **D-2 (was Q-2):** `apply_patch` stays out; `edit` + `write` serve all models. Revisit if GPT-family models become primary.
- **D-3 (was Q-3):** `--shell-env NAME` passthrough is sufficient; no default allowlist in `Dockerfile.sandbox` (secrets opt-in, never opt-out).
