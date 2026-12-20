# WP-1 review (branch achl/wp1, a8d831b..4ab088f)

Reviewer: Opus 5.5, read-only. Sources: triage §5/§6 WP-1 (B1–B8, B39), `wp-1-report.md`, diff `review-a8d831b..4ab088f.diff`, code at 4ab088f in `.worktrees/achl-wp1`. Test suites not re-run. Read-only probes in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/wp1/` (`probe-b2.mts`, `probe-b1.cjs`).

Constraints: file set = `sandbox.ts`, `files.ts`, `proxy.ts`, `budget.ts`, `routes-policy.ts`, `bridge-client.ts` + new `tests/achl/defects-wp1.test.ts`. No change outside it; `config.ts` not touched. No new dependency. AR-1 holds: the only new strings are fixed (`agent exited`, `control_failed`, `management_probe=unsupported_ipv6:<configured target>`). Nothing new goes to a store or a log.

## Spec compliance: ✅

| Item | Done as specified | Fails without fix | Note |
|---|---|---|---|
| B1 | ✅ `splitHostPort` and the checker probe strip `[…]`. Bash `PROBE_SCRIPT` exits 5 on an IPv6 extra target. ENOTFOUND/EAI_AGAIN on an IP literal → exit 5. Mgmt/proxy hosts can't be IPv6: `config.ts:72` already rejects them. | split test: yes. probe test: **no on Windows** (see M-4) | bash branch untested (no harness) |
| B2 | ✅ BOM'd UTF-16 LE/BE and `&#x..;`/`&#..;` decoded before `MACRO_TYPES` | yes (both) | BOM-less UTF-16 / UTF-32 still bypass (I-1) |
| B3 | ✅ 10-min unref'd prune, skipped if re-issued | yes (test 1); test 2 is a guard | |
| B4 | ✅ `studyScope` + price lookup inside `try` → unknown-charge fallback | yes | |
| B39 | ✅ `nonNeg` on the fault path | yes (-1, NaN, Infinity) | no-fault sibling path not fixed (M-1) |
| B5 | ✅ `abort` registers a pending entry. `not_running` rejects that entry first. A snapshot is rejected only on the 5 snapshot codes. These match every code `build_snapshot` raises (`achl-bridge.py:30-60,200`). | yes (both) | |
| B6 | ✅ exit frame → `failPending("agent exited")` | yes (hangs → timeout) | also rejects the snapshot (M-2) |
| B7 | ✅ `close()` wakes the waiter. `events()` returns when closed and the queue is empty. | yes | |
| B8 | ✅ `auth_ok` after `close()` → destroy + reject. `reconnect` re-checks `closed`. | yes | |

Pre-fix count matches the report: 13 of 16 tests fail before the fixes. The 3 that pass are: the B1 live probe (on Windows), the B3 re-issue guard and the B39 valid-cost guard.

## Quality findings

### Important
- **I-1 `app/achl/files.ts:250-257` (B2 residual, fail-open, confirmed by probe).** `decodeXml` falls back to UTF-8 whenever there is no BOM. A `[Content_Types].xml` in UTF-16LE/BE without a BOM (with `<?xml … encoding="UTF-16"?>`), or in UTF-32, decodes to text with NULs between the letters. `MACRO_TYPES` then misses `vbaProject`, and `storeUpload` **accepts** the .xlsx. Probe output: utf16le no BOM ACCEPTED, utf16be no BOM ACCEPTED, utf32le ACCEPTED. With BOM, hex ref, dec ref and mixed case it refuses `macro_refused`. XML 1.0 Appendix F detects UTF-16 without a BOM from `3C 00 3F 00` / `00 3C 00 3F`, and MSXML and System.Xml implement that detection. Whether Office itself opens such a part is **(unverified)**. The rule that security checks fail closed still requires the fix. Fix, one line, as the triage offered: after decoding, `if (t.includes("\0")) return null`. That makes `contentTypes` return null, which gives `file_content_mismatch`. It covers BOM-less UTF-16 and UTF-32. Add one test with BOM-less UTF-16LE.

### Minor
- **M-1 `app/achl/routes-policy.ts:57` (B39 sibling, contract-facing).** The no-fault path accepts any finite number, so `judgeRoute({profile, billedCostUsd:-1})` returns `ok/eligible` with `billedCostUsd:-1`. The contract driver reaches it with raw input (`contract/routes.ts:15`). The root cause is the same helper. Fix: use `nonNeg` there too (then `held` / `MISSING_OR_OVERLAPPING_USAGE`). Check the contract fixtures for a negative-cost case first.
- **M-2 `app/achl/bridge-client.ts:185` (B6).** `failPending` also rejects an in-progress `snap`. A snapshot is a bridge op on the workspace and does not depend on the child. A child that crashes or is lease-killed after `agent_end`, while `/workspace` is being snapshotted, now fails the run (`oneshot.ts:545,786`). This fails closed, but it is wider than the item needs. Fix: on exit, reject only `this.pending` and leave `snap` alone.
- **M-3 `app/sandbox.ts:522,533` (B1).** The new `net.isIP(host) && ENOTFOUND/EAI_AGAIN → control_failed` branch is effectively unreachable. Node skips DNS for IP literals: in the probe, `::1` connects and an `isIP==0` string gets ENOTFOUND. The bracket strip is what actually fixes B1. A residual that predates this change and is outside B1's scope: a *hostname* probe target that fails DNS inside the sandbox still reads `blocked`, and that says nothing about reachability by IP. Owner note: require IP-literal `probeTargets` / `AGENT_MGMT_PROBE_EXTRA` at config time, or treat ENOTFOUND/EAI_AGAIN on any target as `control_failed`.
- **M-4 `tests/achl/defects-wp1.test.ts:463-472` (test gap).** On Windows `getaddrinfo("[::1]")` succeeds (probe: `[::1] connect`), so the live-probe test passes even without the fix. It proves the node-script fix only on a Linux host, where glibc returns EAI_NONAME. The bash IPv6 rejection has no test. The report acknowledges both. Make sure CI runs this file on Linux.
- **M-5 `app/achl/files.ts:101` (predates this change, same check).** `zipEntries` keeps the *last* central-directory entry of a duplicated name (`at.set`). With two `[Content_Types].xml` entries, only the last is checked. Which one Office reads is **(unverified)**. Fix: throw on a duplicate name, which gives `file_content_mismatch`.
- **M-6 `app/achl/bridge-client.ts:65-123` (B8 nit).** `close()` cannot reach a socket that is still in its pre-auth handshake: `this.sock` is set only at `auth_ok`. That socket now dies at `auth_ok` or at the 10 s auth timer, so the leak is bounded. Optional: keep the handshake socket in a field and destroy it in `close()`.

### Checked, no finding
- **B3 timers.** revoke → re-issue → revoke within 10 min: the first timer prunes 10 min after the *first* revoke, which is a few minutes early for the second. Harmless, because readers run right after revoke (`oneshot.ts:544,779,940`). The timers are unref'd and expiry goes through `revoke`, so expired grants are pruned too.
- **B5 stale abort entries.** The agent answers `abort` with `{type:"response",command:"abort",success:true}` and no id (`wss_stream.rs:3141`, `:1495/1811/2279`). `onChildLine` matches it by type, so the entry is cleared. Edge case: the child dies after an abort was forwarded, and `not_running` for a later `get_state` arrives before the exit frame. The abort entry absorbs that `not_running`, and the B6 exit `failPending` then rejects the `get_state`. Reconnect also clears entries. No hang.
- **B7 / fatal.** `fatal` sets `closed` and `queue=[e]`, so the iterator throws first and then ends. `close()` is called only in cleanup (`oneshot.ts:1015`), after `awaitEnd`, so the iterator ending as `done` → "exit" cannot misclassify a live run.
- **B8 reconnect.** The `closed` check after `await this.open()` is redundant with the `auth_ok` check, but harmless. A double `fail()` from the `close` event is a no-op.
- **B4.** If `studyScope` throws, the fallback `charge(…, null)` most likely throws as well, and the existing `failures++` counts it. That is the intended terminal fail-closed counter.
- **B2 decoding.** CDATA is not possible in attribute values, and `ContentType` is always an attribute. Nested refs (`&#38;#x76;`) only cause false refusals, which fail closed. Mixed case is covered by `/i`. A lone surrogate or an out-of-range ref maps to `""` with no throw. DTD entity tricks are out of reach because OPC forbids DTDs.

## Verdict: changes required
Fix I-1 (one line + one test). M-1 and M-2 are recommended in the same pass. M-3 to M-6 are optional or for the owner.
