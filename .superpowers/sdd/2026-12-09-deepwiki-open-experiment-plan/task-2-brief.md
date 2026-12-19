### Task 2: LLM seam — Settings, Run, JSON salvage, Meter, FakeLLM, GeneratorLLM

`difficulty: normal` — small, fully specified behaviour.
Checks covered: FR-LLM-02/03 behaviour used by every check; Review Focus 1.

**Files:**
- Create: `api/services/wiki/understanding/llm.py`, `api/services/wiki/understanding/fake.py`
- Test: `tests/backend/understanding/test_und_llm.py`

**Interfaces:**
- Consumes: `api.chat.ChatStreamer.create(provider=, model=, model_config=)`, `ChatStreamer.respond_stream(prompt) -> AsyncIterator[str]`, `api.config.get_model_config(provider, model) -> {"model_kwargs": dict}`, `api.config.configs["default_provider"]`. Import them into `llm.py` by name (`from api.chat import ChatStreamer`, `from api.config import configs, get_model_config`) so tests can monkeypatch `llm.ChatStreamer` / `llm.get_model_config`.
- Produces (`llm.py`):
  - `STEP_ROLES: dict[str, str]` = `extract, summarize.reduce, rollup.component, rollup.repo, brief.capability, brief.entity, brief.purpose, brief.glossary, brief.question, uc.phrase, rule.phrase, preflight` → `summarizer`; `plan.A, plan.B` → `planner`; `write.page, write.section, write.purpose, fn.page` → `writer`; `repair` → `repair`.
  - `role_of(step: str) -> str` — strips a trailing `.repair`; unknown step → `ValueError`.
  - `tok(text: str) -> int` (PC-1).
  - `@dataclass(frozen=True) class Settings` with fields `context_window: int = 32768`, `budgets_in: dict[str,int]`, `max_out: dict[str,int]` (PC-1 values via `field(default_factory=...)`), `file_max_tokens: int = 6000`, `parallel_requests: int = 4`, `max_chunks: int = 8`, `flows_max_depth: int = 6`, `consensus_votes: int = 3`, `max_questions: int = 20`, `max_pages: int = 80`, `max_use_case_pages: int = 150`, `functional_max_pages: int = 250`, `min_chars: int = 800`, `retries: int = 2`, `language: str = "en"`; `__post_init__` raises `ValueError("context_too_small")` when `context_window < 16384`; `out(role) = min(max_out[role], floor(0.25·cw))`; `B(role) = min(budgets_in[role], floor(0.9·cw) − out(role))`; `classmethod from_env() -> Settings`; `with_budget(role: str, value: int) -> Settings` (copy with `budgets_in[role] = value`).
  - `CallRecord{step: str, role: str, prompt_tokens: int, output_tokens: int, ok: bool}` (dataclass).
  - `class Meter: records: list[CallRecord]; add(rec) -> None; summary() -> dict[str, dict[str, int]]` (per step: `calls, in_total, out_total, max_in, max_out`); `totals() -> dict[str, int]` (`calls, in_total, out_total`).
  - `class LLM(Protocol): async def __call__(self, prompt: str, *, step: str, temperature: float | None, max_tokens: int | None) -> str`.
  - `parse_json_lenient(text: str) -> Any | None` — strip ```` ```json ```` fences, take from the first `{` or `[` to the matching last `}`/`]`, drop trailing commas (`re.sub(r",\s*([}\]])", r"\1", s)`), `json.loads`; None on failure.
  - `@dataclass class Run: llm: LLM; settings: Settings; meter: Meter; sem: asyncio.Semaphore`; `@classmethod create(cls, llm, settings: Settings | None = None) -> Run`; `async call(self, prompt: str, *, step: str, temperature: float = 0.2, max_tokens: int | None = None) -> str` (acquires `sem`; `max_tokens` default `settings.out(role_of(step))`; on exception retries up to `settings.retries` times, recording each attempt with `ok=False`, then re-raises); `async call_json(self, prompt: str, schema: type[T], *, step: str, temperature: float = 0.2, max_tokens: int | None = None) -> T | None` (parse → `schema.model_validate`; on failure one call with step `f"{step}.repair"` and prompt `REPAIR_JSON`; then None).
  - `REPAIR_JSON = "Your previous answer was not valid JSON for this schema.\nError: {error}\nSchema: {schema}\nPrevious answer:\n{answer}\nReturn only the corrected JSON object."` (answer cut to 4000 chars; schema = `json.dumps(schema.model_json_schema())`).
  - `class GeneratorLLM(provider: str | None = None, model: str | None = None)` — `__call__` copies `get_model_config(provider, model)["model_kwargs"]`, overrides `temperature` / `max_tokens` only when the key exists in that dict, builds `ChatStreamer.create(provider=..., model=..., model_config=cfg)`, joins `respond_stream(prompt)`. Provider default `configs["default_provider"]`.
- Produces (`fake.py`):
  - `ECHO: dict[str, Callable[[str], str]]` — deterministic responders keyed by step; this task registers `ECHO["preflight"] = lambda p: "OK"`. Later tasks add entries in this file.
  - `class FakeLLM(script: dict[str, str | list[str] | Callable[[str], str]] | None = None, *, echo: bool = False)`; `calls: list[tuple[str, str, str]]` (step, prompt, answer); `__call__` resolves `script[step]` (a `list` is consumed in order, its last item repeats; a callable gets the prompt), else `ECHO[role-independent step]` when `echo=True` (a `.repair` step falls back to `ECHO[base step]`), else raises `KeyError(step)`.

- [ ] **Step 1: Write the failing tests**

```python
import asyncio, pytest
from pydantic import BaseModel
from api.services.wiki.understanding import llm as L
from api.services.wiki.understanding.fake import FakeLLM
pytestmark = pytest.mark.asyncio

class S(BaseModel):
    a: int

def test_budgets():
    s = L.Settings()
    assert (s.out("writer"), s.B("writer")) == (8000, 21491)
    assert s.B("summarizer") == 9000 and s.B("planner") == 21491
    s16 = L.Settings(context_window=16384)
    assert (s16.out("writer"), s16.B("writer")) == (4096, 10649)
    assert L.Settings().with_budget("writer", 10000).B("writer") == 10000
    with pytest.raises(ValueError, match="context_too_small"):
        L.Settings(context_window=8192)

def test_role_of():
    assert L.role_of("plan.A.repair") == "planner" and L.role_of("write.section") == "writer"
    with pytest.raises(ValueError):
        L.role_of("nope")

def test_parse_json_lenient():
    assert L.parse_json_lenient('```json\n{"a": 1,}\n```') == {"a": 1}
    assert L.parse_json_lenient('Here you go: {"a": [1, 2,]} thanks') == {"a": [1, 2]}
    assert L.parse_json_lenient("") is None and L.parse_json_lenient('{"a": ') is None

async def test_call_json_repair_then_ok():
    run = L.Run.create(FakeLLM({"plan.A": "no json here", "plan.A.repair": '{"a": 2}'}))
    assert (await run.call_json("p", S, step="plan.A")).a == 2
    assert [r.step for r in run.meter.records] == ["plan.A", "plan.A.repair"]

async def test_call_json_gives_none():
    run = L.Run.create(FakeLLM({"plan.A": ["", '{"b": 1}']}))
    assert await run.call_json("p", S, step="plan.A") is None

async def test_call_retries_then_raises():
    n = {"i": 0}
    def boom(p):
        n["i"] += 1
        if n["i"] < 3: raise RuntimeError("transient")
        return "ok"
    run = L.Run.create(FakeLLM({"extract": boom}))
    assert await run.call("p", step="extract") == "ok"
    assert [r.ok for r in run.meter.records] == [False, False, True]

async def test_parallel_limit():
    live = {"now": 0, "max": 0}
    class Slow:
        async def __call__(self, prompt, *, step, temperature=None, max_tokens=None):
            live["now"] += 1; live["max"] = max(live["max"], live["now"])
            await asyncio.sleep(0.01); live["now"] -= 1; return "x"
    run = L.Run.create(Slow(), L.Settings(parallel_requests=2))
    await asyncio.gather(*(run.call("p", step="extract") for _ in range(5)))
    assert live["max"] == 2

async def test_meter_summary():
    run = L.Run.create(FakeLLM({"extract": "abc"}))
    await run.call("hello world", step="extract"); await run.call("hi", step="extract")
    s = run.meter.summary()["extract"]
    assert s["calls"] == 2 and s["max_in"] == L.tok("hello world") and s["out_total"] == 2 * L.tok("abc")

async def test_fake_llm():
    f = FakeLLM({"extract": ["1", "2"]}, echo=True)
    assert [await f("p", step="extract", temperature=None, max_tokens=None) for _ in range(3)] == ["1", "2", "2"]
    assert await f("p", step="preflight", temperature=None, max_tokens=None) == "OK"
    with pytest.raises(KeyError):
        await FakeLLM()("p", step="extract", temperature=None, max_tokens=None)

async def test_generator_llm_overrides(monkeypatch):
    seen = {}
    class FakeStreamer:
        async def respond_stream(self, prompt):
            for c in ["he", "llo"]: yield c
    def create(*, provider, model, model_config):
        seen.update(provider=provider, cfg=model_config); return FakeStreamer()
    monkeypatch.setattr(L.ChatStreamer, "create", staticmethod(create))
    monkeypatch.setattr(L, "get_model_config", lambda p, m: {"model_kwargs": {"model": "m", "temperature": 0.7}})
    out = await L.GeneratorLLM("openai", "m")("p", step="extract", temperature=0.2, max_tokens=100)
    assert out == "hello" and seen["cfg"]["temperature"] == 0.2 and "max_tokens" not in seen["cfg"]
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_llm.py -v -p no:cacheprovider`
Expected: FAIL (`ModuleNotFoundError`).

- [ ] **Step 3: Implement `llm.py` and `fake.py`** per the Interfaces block. `Run.call` records `CallRecord(step, role_of(step), tok(prompt), tok(answer), ok)`.

- [ ] **Step 4: Run tests to verify they pass** — same command. Expected: PASS.

- [ ] **Step 5: Run the full new suite.** Expected: all pass.

---

