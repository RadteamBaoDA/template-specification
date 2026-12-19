# Task 2 report: LLM seam

## Files
- Created `api/services/wiki/understanding/llm.py`
- Created `api/services/wiki/understanding/fake.py`
- Created `tests/backend/understanding/test_und_llm.py` (verbatim from brief, no edits)

## Deviations
- `Run.call_json`: the brief's `test_call_json_gives_none` feeds `""` as the first answer. The repair call then uses step `plan.A.repair`, which `FakeLLM` does not script (echo is off), so it raises `KeyError`. `call_json` catches exceptions from the repair call and returns `None`. Without this the test cannot pass, and it matches "the run never crashes".
- `Run.call` retries sleep-free (brief gives no backoff).
- `Run.meter` and `Run.sem` have defaults (`sem` is built from `settings.parallel_requests` in `__post_init__`) so `Run(llm, settings)` and `Run.create` both work.
- `tok()` caches the tiktoken encoder (and a `None` fallback) with `lru_cache`.
- Pytest emits PytestWarning on sync tests because the brief's `pytestmark = pytest.mark.asyncio` applies module-wide. Harmless.

## Test output
```
tests/backend/understanding/test_und_llm.py: 10 passed
full suite excluding test_und_parsers.py (other task, collection error): 19 passed
```
Full suite as-is fails collection on `tests/backend/understanding/test_und_parsers.py` (not mine).
CRLF check: 0 for all three files.
