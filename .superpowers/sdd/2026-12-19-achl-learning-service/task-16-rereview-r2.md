### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

Paths are relative to `sample-code/learner/`, at head ce1a5c0. On the host I ran `tests/test_adapter_proposer.py` and `tests/test_convert.py`: 23 passed.

1. **I-2 — ADDRESSED.** `achl_learner/convert.py:38-45`: `_lists` now starts from `{}` and sets a key only when its `active:` or `deferred:` line is present. `tree_to_draft` merges that result into a manifest that starts empty (`convert.py:62,77`).
   - **Real path checked** with a scratch script on the fixture STUDY:
     - `base_harness()` → harness2 `write_tree` writes `tool_descriptions/tool_guidance.md`. It exists, with length 0 (it comes from the always-on path).
     - `adapter.draft(...)` → `manifest == {}`. The item ids round-trip as `['workbook-enumerate@1', 'office-base']`.
   - **Tests:**
     - `tests/test_adapter_proposer.py:190-193` (`test_base_draft_inherits_parent_tools`) runs the real `base_harness` path.
     - `tests/test_convert.py:252-256` covers an empty file → `{}`, and an `active:`-only file → only `active`.
2. **Resumed parent digest (Minor) — ADDRESSED.** `achl_learner/adapter.py:115-118`: `rollout_parent` is now set before the `done` cache check whenever `harness_dir is None`.
   - **Test:** `tests/test_adapter_proposer.py:196-201`. Its second `execute` does hit the cache, because `done` is always written at `adapter.py:140`. The test does not count rollouts, but the code path is deterministic.
3. **New-item id collision (Minor) — ADDRESSED.** `achl_learner/convert.py:47-50`: any item that is new or changed gets the id `<base>-<sha8>`. An unchanged item keeps its parent id.
   - **Tests:** `tests/test_convert.py:259-265` covers the collision case. The change to `test_convert_maps_components` (`test_convert.py:228`, now `startswith("doc-review-")`) is correct, because there is no parent there, so the skill is new.
   - No other code or test relies on bare new-item ids. The only id readers are `adapter.py:28` and `convert.py:49`.
4. **Malformed `treeTarB64` (Minor) — ADDRESSED.** `achl_learner/proposer.py:44` now uses `b64decode(..., validate=True)`.
   - `proposer.py:167` maps `(tarfile.TarError, ValueError)` to `ProposerError` `from None`. `binascii.Error` is a `ValueError`, so it is caught.
   - **Test:** `tests/test_adapter_proposer.py:204-211`.
5. **Dockerfile clean export (supply chain) — ADDRESSED.** `Dockerfile:10-17`:
   - **Pin check:** the HEAD == pin check is kept in its own `RUN`, and it fails closed with `exit 1`.
   - **Install source:** the wheel source is now `git archive 6868817… | tar -x -C /opt/harness2`. The final stage copies only `/opt/harness2`. Ignored files (`build/`, `*.egg-info`) and the working tree cannot reach the wheel.
   - **Dropping the porcelain/autocrlf check is sound:** the archive reads committed blobs at the pin, so working-tree state no longer matters.
   - **Fail-closed:** the archive pipe runs without `pipefail`. A missing pin object would already have failed the HEAD check. An empty extract would then fail at `pip install`, because there is no `pyproject.toml`.
   - **pip install from the archive works:** the pin's `pyproject.toml` has a static `version = "0.1.0"`, with no setuptools-scm.
   - **Pin contents:** there is no `.gitattributes` at the pin (so no export-ignore or eol rewrite), and the clone's `.git/config` does not set autocrlf.
   - The implementer reports the container build passed and 32 tests passed in the container. I did not re-run them, per the scope.

Implementer notes judged:
- `test_h2_demo.py` fails on the Windows host because there is no `fcntl`. That is acceptable: it is POSIX-only (harness2 declares POSIX), the failure predates this round, and the container covers it.
- The `test_convert_maps_components` change is correct, as described in item 3.

### New Breakage in the Fix Diff (severity + file:line, or None)

None.

### Out-of-Scope Observations (or None)

- `achl_learner/proposer.py:167`: catching a bare `ValueError` is broad. If `ProposerError` subclasses `ValueError`, the size-cap error raised inside `_untar` would be re-wrapped as "unreadable". It would still be a `ProposerError`, so this is cosmetic only.
- The carried-over note still stands: nothing in `app/achl/*.ts` consumes `packageDraft` yet. When that route is built, it must treat absent `active` or `deferred` as "inherit from the parent" (`buildPackage` currently requires both).

### Verdict — **Fix round:** All findings addressed, no new Critical/Important breakage
