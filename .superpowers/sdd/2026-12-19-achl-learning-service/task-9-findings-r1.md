# Task 9 — fix round 1 findings (review base 0d8a9d2, head 0288435)

Spec: SPEC-ACHLSVC-001 §7.2, D-12, D-13, AR-1. Principle: the scan must never return a false `clean` — anything it could not scan is `scan_failed`.

## Important
I-1 (also automated security HIGH) `scan.py:64`: `SecretsCollection.scan_file(real_path)` keeps detect-secrets' name-based filters (`is_non_text_file`, `is_lock_file`), so e.g. `a.svg` with `AKIA[synthetic-fixture]` and `package-lock.json`/`poetry.lock` are never secret-scanned → `clean`. Fix: pattern plugins run on every text the gate decided to scan: scan a temp copy under a neutral name (as `scan.py:133-137` does for docs) or call the plugins on the text directly. Tests: svg with planted AWS key → secret_blocked; lock file with planted key → secret_blocked.
I-2 (also automated security MEDIUM) `scan.py:23,130`: code/config classification by suffix only; `.env` (suffix ""), `.env.*`, `.npmrc`, `.pypirc`, `.netrc`, `Dockerfile`, other extensionless files skip entropy plugins. Fix: classify on `p.name` too (dotfile configs and `.env*`); run entropy plugins on extensionless files. Test: `.env` with `BLOB="<40 hex>"` → secret_blocked.
I-3 `scan-corpus/gen_corpus.py:245-263`: secret corpus lacks spec-required hard negatives (UUIDs, sha1/sha256 hashes, base64 image data URIs, spreadsheet IDs). Fix: add them; measure and report the FP rate next to recall; keep or change base64_limit/hex_limit based on measurement and record truthfully in `.secrets.baseline-config.json` (tuned_on note must reflect what was actually measured). Recall on planted secrets must stay 1.0; if recall needs the limits that cause FPs on hashes, keep recall and record the FP rate.
I-4 `scan.py:114,162`: missing/non-directory root → `clean` with `files: []`. Fix: `main` returns `scan_failed` code `NO_OUTPUT_DIR` unless `root.is_dir()`. Test.
I-5 `test_scan.py:191-196`: entropy-gating test is vacuous (detect-secrets entropy plugins match only quoted strings). Fix: put a quoted high-entropy token (e.g. `blob = "<44 b64>"`) in the docx; confirm (in report) the test fails when `.docx` is added to CODE_EXT.

## Promoted minors (RULING: security/false-result relevant, cheap)
M-2 duplicate findings: `〒123-4567` counted twice (`pii_rules.py:69` and `:104-106`); `sk-ant-…` reported as both openai and anthropic — use `sk-(?!ant-)` in `secrets_plugins.py:9`. Dedupe overlapping same-type ranges.
M-3 `pii_rules.py:59`: all-same-digit runs (e.g. 13 zeros) pass Luhn → reject all-same-digit numbers for credit_card / jp_my_number / vn_cccd.
M-5 `scan.py:90-100`: no size cap before `anydoc.to_markdown`; add `st_size` pre-check (50 MiB, same as the text cap) → `scan_failed` code `TOO_LARGE`.
M-6 `scan.py:117`: file names echoed in `path` but never scanned; a secret/email in a file name is printed verbatim. Fix: run secret plugins + PII on the relative path; on any finding, replace `path` with `"<redacted-name-<n>>"` and add a finding of the matching type (counts/ranges over the name, no value).

## Ruled, no change
- Precedence secret_blocked > scan_failed > pii_warn > clean: accepted (fails closed).
- Binary/unknown → scan_failed BINARY_UNSUPPORTED: accepted; image-output allowlist is an owner question (Q) for later, default stays fail-closed.
