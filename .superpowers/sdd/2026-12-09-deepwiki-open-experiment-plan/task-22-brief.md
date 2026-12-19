### Task 22: Phrasing with step lock, slot check, templates, rule statements (FA-UC-06..08, FA-RUL-04)

`difficulty: hard` — validation of LLM output against the model is the core safety rule.
Checks covered: AC-75; H2 template share; FA-UC-08.

**Files:**
- Create: `api/services/wiki/understanding/fn_phrase.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["uc.phrase"]`, `ECHO["rule.phrase"]`)
- Test: `tests/backend/understanding/test_und_fn_phrase.py`

**Interfaces:**
- Consumes: `Run`, `tok` (Task 2); `UseCase`, `Step`, `UCException` (Task 20); `Rule` (Task 19); `Brief`; `u.labels`, `top_business_label` (Task 7); `text_for_key`.
- Produces:
  - `TEMPLATES: dict[str, dict[str, str]]` for `en` and `vi` (PC-25), keys and English text:
    `actor_action` "{actor} opens {screen} and chooses \"{label}\"." · `validate_input` "The system checks the entered data ({rules})." · `check` "The system checks that {subject} allows the action ({rule})." · `read` "The system reads {entity}." · `calculate` "The system calculates {target} ({rule})." · `write` "The system {op_verb} {entity}." (`op_verb`: create → "creates", update → "updates", delete → "deletes") · `transition` "{entity} changes from {from} to {to}." · `notify` "The system sends a notification by {channel}." · `publish` "The system publishes a message to {topic}." · `call_external` "The system calls {system}." · `result` "The system shows \"{message}\" and opens {screen}." · `exc_guard` "If the condition is not met, the system shows \"{outcome}\"." · `exc_validation` "If {field} is invalid, the system shows \"{outcome}\"." · `exc_permission` "If the user does not have the required role, the action is denied." · `exc_error_handler` "If the request fails, the system shows \"{outcome}\"." · `rule_required` "{label} is required." · `rule_max_length` "{label} must be at most {value} characters." · `rule_min_length` "{label} must be at least {value} characters." · `rule_max` "{label} must be at most {value}." · `rule_min` "{label} must be at least {value}." · `rule_fallback` "Condition: `{condition}`" · scenario templates `ts_main` "Perform the use case with valid data." / `ts_exception` "{condition_text}" / `ts_boundary` "Enter boundary values for {field}." / `ts_role` "A user with role {role} tries the action." / `ts_state` "{entity} is in state {state}."; the `vi` set translates each (`actor_action` "{actor} mở {screen} và chọn \"{label}\"." etc.; write all of them).
  - `slot_text(uc, u) -> dict[str, dict[str, str]]` — per step/exception id, the business wording of each slot: screens and fields by their top thing label, labels/messages as their text, entities by Brief business name, roles and states unchanged.
  - `template_sentence(item: Step | UCException, slots: dict[str, str], language) -> str`.
  - `allowed_tokens(item, slots) -> dict[str, set[str]]` — `numbers` (all integers in slot values), `messages` (slot message/outcome texts), `states`, `roles`.
  - `slot_check(sentence: str, allowed: dict[str, set[str]], *, all_states: set[str], all_roles: set[str]) -> bool` (FA-UC-08): every integer in the sentence is in `numbers`; every quoted text (`"…"`, `“…”`, `«…»`) is in `messages`; every token equal to a known state name is in `states`; every token equal to a known role is in `roles`.
  - `class PhraseOut(BaseModel)`: `title: str`, `goal: str`, `steps: list[IdText]`, `exceptions: list[IdText]` with `IdText{id: str, text: str}`.
  - `build_phrase_prompt(uc, slots, digest, excerpts: dict[str, str], language) -> str` — SYSTEM: "You write the business wording of one use case in {language}. One sentence per given step id and exception id, in the given order; do not add, remove or reorder ids; no code identifiers, file paths or framework names; keep numbers, quoted messages, states and roles exactly as given. JSON only: {\"title\": verb + object, \"goal\": one sentence, \"steps\": [{\"id\", \"text\"}], \"exceptions\": [{\"id\", \"text\"}]}." USER: `<digest>` + `<use_case id kind actors trigger>` + one line per step `<step id="S1" type="check">slot=value; …</step>` + exceptions `<exception id="E1" kind="guard">…</exception>` + `<conditions>` ±5 source lines per check/exception; the excerpts are dropped (largest first) until `tok(prompt) ≤ 4000`.
  - `async def phrase_use_case(run, uc, u, brief, language) -> dict` — `call_json(step="uc.phrase", max_tokens=1000)`; step lock (FA-UC-07): ids of `steps` and `exceptions` must equal the model's ids in order → else one retry (second `uc.phrase` call) → else all template sentences (`locked=False`); each sentence failing `slot_check` → its template sentence; returns `{"title", "goal", "steps": {id: text}, "exceptions": {id: text}, "templates_used": n, "retried": bool, "locked": bool}`; title fallback = action label + entity business name; goal fallback = template of the result step.
  - `async def phrase_rules(run, rules, u, language) -> None` — validations of standard constraints get templates (label = top thing label of the target's field/column, else target); guards and calculations in batches of 20 per `call_json(step="rule.phrase")` with `{"items": [{"id", "text"}]}`; a missing or slot-failing sentence → `rule_fallback`.
  - ECHO: `uc.phrase` → title "Use case", goal "Goal of the use case.", every `<step id=…>` → "The system performs this step.", every `<exception id=…>` → "The request is rejected."; `rule.phrase` → every id "The condition must hold.".

- [ ] **Step 1: Write the failing tests**

```python
async def test_step_lock_added_step_rejected_then_templates():          # AC-75
    added = {"title": "Approve order", "goal": "g", "steps": [{"id": f"S{i}", "text": "x"} for i in range(1, 8)],
             "exceptions": [{"id": f"E{i}", "text": "y"} for i in range(1, 5)]}           # S7 does not exist
    run = Run.create(FakeLLM({"uc.phrase": [json.dumps(added), json.dumps(added)]}))
    out = await phrase_use_case(run, uc_approve, u, u.brief, "en")
    assert not out["locked"] and out["retried"] and list(out["steps"]) == [s.id for s in uc_approve.steps]
    assert out["steps"]["S5"] == "The system sends a notification by email."
    assert sum(1 for s, _, _ in run.llm.calls if s == "uc.phrase") == 2

async def test_step_lock_reordered_rejected():
    ...

async def test_slot_check_replaces_sentence():                          # FA-UC-08
    good = {"title": "Create order", "goal": "g",
            "steps": [{"id": s.id, "text": "Fine."} for s in uc_create.steps],
            "exceptions": [{"id": e.id, "text": "Fine."} for e in uc_create.exceptions]}
    good["exceptions"][1]["text"] = "If the quantity is above 101, show \"Too many\"."
    out = await phrase_use_case(Run.create(FakeLLM({"uc.phrase": json.dumps(good)})), uc_create, u, u.brief, "en")
    assert out["locked"] and out["templates_used"] == 1
    assert out["exceptions"]["E2"] == 'If Số lượng is invalid, the system shows "Quantity must be at most 100; Quantity must be at least 1".'

def test_slot_check_rules():
    a = {"numbers": {"100"}, "messages": {"Insufficient stock for this order"}, "states": {"PENDING"}, "roles": {"MANAGER"}}
    kw = dict(all_states={"PENDING", "APPROVED"}, all_roles={"MANAGER", "SALES"})
    assert slot_check('Show "Insufficient stock for this order" when over 100.', a, **kw)
    assert not slot_check("Only SALES can do it.", a, **kw) and not slot_check("It becomes APPROVED.", a, **kw)

async def test_prompt_size_cap():                                        # H3
    run = Run.create(FakeLLM(echo=True))
    await phrase_use_case(run, uc_with_long_excerpts, u, u.brief, "en")
    assert run.meter.summary()["uc.phrase"]["max_in"] <= 4000

async def test_rule_statements():
    await phrase_rules(Run.create(FakeLLM(echo=True)), rules, u, "en")
    assert next(r for r in rules if r.id == "BR-ORD-02").statement == "Tên khách hàng is required."
    assert next(r for r in rules if r.id == "BR-ORD-05").statement == "The condition must hold."
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_phrase.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `fn_phrase.py` and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

