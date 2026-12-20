### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

Paths relative to `sample-code/learner/`, at head 077fcf0.

1. **I-1 — ADDRESSED.** `achl_learner/adapter.py:166-185`: `validate_tree` now rejects `kind_of(...) in ("code","unknown")`, and the error text names only the three packaged components ("not packaged (R3, rejected)"). `tests/test_adapter_proposer.py:674-683` now expects `scripts/`, `plugin/` and `sub_agents/` to be rejected.
2. **I-2 — NOT ADDRESSED in practice.** `achl_learner/convert.py:265,286-288` leaves the manifest as `{}` only when `tool_descriptions/tool_guidance.md` does not exist. That never happens for a real tree:
   - `RustAgentSubstrate` declares `always_on=("systemprompt.md", "tool_descriptions/tool_guidance.md")` (`achl_learner/substrate.py:16`).
   - harness2 `write_tree` writes an empty file for every always-on path the tree lacks (harness2 `harness2/core/tree.py:170-174`). The parent release carries no `tool_guidance` item (the fixture STUDY has only prompt and skill items), so `base_harness()` always produces an empty `tool_guidance.md`.
   - `_lists("")` then returns `{"active": [], "deferred": []}`.
   - I checked this on the fixture: `adapter.draft(adapter.base_harness())["manifest"] == {'active': [], 'deferred': []}`.

   Every [H] rollout draft and every candidate inherits the base tree, so it still clears the parent's tools. The new test (`tests/test_convert.py:845-847`) covers only a hand-built tree without the file.

   **Fix:** have `_lists` return only the keys whose `active:` or `deferred:` line is actually present: start from `{}` and set a key only when its line is found. Add a test that `adapter.draft(adapter.base_harness())["manifest"] == {}`.
3. **I-3 — ADDRESSED.** `achl_learner/worker.py:62-74` wraps `run_domain` in a `/dev/null` sink with both `redirect_stdout` and `redirect_stderr`. The redirect is not an exception handler, so exceptions still propagate and the streams are restored on exit. Abstention and adoption still come from the summary files (`_adopted`), not from the return value.
   - The worker's own handler (`worker.py:222-223`) sits outside the redirect and still logs `type(exc).__name__` to stderr, so its behaviour is unchanged.
   - harness2 core has no `logging` handlers. Its only `subprocess` use is in the base `Proposer` CLI path, which `BeProposer.call` overrides. So nothing bypasses the redirect.
   - The test (`tests/test_worker.py:897-910`) uses a noisy stub for `run_domain` instead of a real `validate_tree` failure. It still proves the sink on both streams, which is the property that matters.
4. **I-4 — ADDRESSED.** `Dockerfile:34-39`: the pin check now also requires `git -c core.autocrlf=true status --porcelain --untracked-files=all` to be empty, and the failure message is updated.
   - Concern (1) judged sound. I simulated a CRLF checkout whose index records the CRLF size, as Docker COPY preserves it, then forced a re-hash by touching the file. Results:
     - `autocrlf=false` → ` M` (this is the implementer's 133 files)
     - `autocrlf=true` → clean
     - same-size content edit → ` M`
     - new file → `??`
   - Only pure line-ending differences are masked, which is harmless.
   - Residual gap: see Out-of-Scope.
5. **Item-id round trip — ADDRESSED.**
   - `adapter.py:72-86,107-108,130-131` builds a path→{id, sha256} map from the parent items.
   - `convert.py:247-288` gives an unchanged item the parent's id and a changed item the id `<name>-<sha8>`. Every prompt and skill item carries `sha256`.
   - Concern (4): `sha256_hex` = `hashlib.sha256(text.encode("utf-8")).hexdigest()`. That matches `app/achl/packages.ts:113-135`, which hashes `Buffer.from(item.text, "utf8")` to hex.
   - The new ids pass the BE id checks (non-empty, unique, no dot or forbidden extension).
   - Tests: `tests/test_convert.py:862-874` and `tests/test_adapter_proposer.py:790-799`. I ran the latter: 1 passed. `write_tree` does not autotrigger, so the base tree's text is byte-identical to the parent's.
6. **M-1 — ADDRESSED.** `proposer.py:345-346` maps `OSError` and `ValueError` to `ProposerError` with `from None`, so the leak path is not chained. That covers `URLError`, timeouts and the leak-glob hit, and `_tar_b64` is evaluated inside the `try`. Tests: `test_adapter_proposer.py:702-713,733-740`.
7. **M-2 — ADDRESSED.** `tests/fake_be.py:598-622` adds scripted error statuses. `test_adapter_proposer.py:716-730` tests 402 and 412 → `ProposerError` with the status in the message, and the misnamed test is renamed.
8. **M-3 — ADDRESSED.** `test_adapter_proposer.py:642` imports `GRADER_VERDICT_MARKERS`, which exists at harness2 `harness2/core/context.py:419` on the pin.
9. **M-5 — ADDRESSED (per ruling).** `worker.py:430-440,525-547`: `_gates` derives each gate from its input, and `test_worker.py:941-951` flips each input. Concern (2) is acceptable given there is no BE read endpoint: `liveParentDigest` comes from the lease reply and `parentDigest` from the rollouts actually run, and the code comment states that the BE rechecks on submit. Notes:
   - Both values trace to the same lease field, so the stale-parent gate can fire only when `rollout_parent` is `None` (see New Breakage).
   - At the call site `reproduced` is always non-empty, because step 4 already returned otherwise.
   - L0 is always PASS, because step 7 already dropped code or unknown trees. L2 can fail only on `normalize_rel`.
   - The gates are now honest about their inputs but still almost constant in practice. That follows from how the ruling defines them.
10. **M-6 — ADDRESSED.** `convert.py:213-233` classifies as `code`: `/scripts/` anywhere in the path, a list of executable extensions, or a `#!` first line. Prompt and SKILL.md paths match first, so they are unaffected. `validate_tree` passes the file text through. Test: `tests/test_convert.py:850-859`.
11. **M-8 — ADDRESSED.** `proposer.py:314-327` caps an editor tree at 2000 members and 8 MiB in total, and rejects symlinks and hardlinks, while keeping `filter="data"`. `TarError` is mapped at `proposer.py:355-358`. Tests: `test_adapter_proposer.py:758-787` (oversize, symlink, 2001 members).
12. **M-10 — ADDRESSED.** `worker.py:471-495`: the arm contract is `{resolved, tree, lesson}` or `None`. A resolved arm with a tree skips step 6, and its candidate still goes through the step-7 filter and the holdout. Concern (3) is sound. Both branches are tested at `test_worker.py:925-938`.

### New Breakage in the Fix Diff (severity + file:line, or None)

- **Minor — `achl_learner/adapter.py:134-143`.** `rollout_parent` is set only after the `done` cache-hit return. If a re-leased study resumes with its baseline runs already cached, `parentDigest` is `None`. `decide_evidence` then fails closed with STALE_PARENT_RELEASE (`qualify.py:179-181`), and `be.evaluation` is sent `parentDigest: null`, which the BE may refuse. **Fix:** set `self.rollout_parent` before the cache check whenever `harness_dir is None`.
- **Minor — `achl_learner/convert.py:247-252`.** A new item with no parent entry gets its bare base name as id. A new `skills/office-base/SKILL.md` would then collide with an unchanged parent prompt id `office-base`, and the BE would reject the draft with "duplicate item id". This is unlikely. One fix is to suffix new ids with `-<sha8>` as well.
- **Minor — `achl_learner/proposer.py:318-327`.** `base64.b64decode` raises `binascii.Error`, a `ValueError`, outside the `TarError` mapping. A malformed `treeTarB64` therefore escapes as a raw `ValueError` instead of a `ProposerError`.

### Out-of-Scope Observations (or None)

- **Dockerfile clean-tree check.** `git status --porcelain` does not list ignored files. harness2 ignores `/build/` and `*.egg-info/`, and a stale `build/lib/...` in the build context can end up in the wheel that `pip install /opt/harness2` builds. A `--ignored` check is not an option: the host clone holds ignored `__pycache__/*.pyc` files, so the build would fail. The more robust approach is to install from `git archive <pin>` extracted to a clean directory, which also makes the porcelain check unnecessary. The check is advisory in any case, since the context also supplies its own `.git`.
- **No BE consumer for `packageDraft` yet.** `packageDraft` has no consumer in `app/achl/*.ts` yet, and `buildPackage` (`packages.ts:123-124`) requires `input.active` and `input.deferred`. The controller's "BE inherits parent lists" ruling must be honoured when that BE route is built.

### Verdict — **Fix round:** Findings remain open (list).

- **I-2 (Important):** the always-on empty `tool_guidance.md` still produces `{"active": [], "deferred": []}` for every real tree, so tools are still cleared. The other 11 findings are addressed. The three new items are Minor.
