### Task 9: Brief naming with consensus, verification, unknowns, self-resolution, digest

`difficulty: hard` — consensus and the four verification rules are subtle.
Checks covered: AC-71, AC-72, AC-73; FA-BRF-10..15, 20..24, 30..32, 3.6, 50 at experiment scope.

**Files:**
- Create: `api/services/wiki/understanding/brief_naming.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["brief.capability"]`, `["brief.entity"]`, `["brief.purpose"]`, `["brief.glossary"]`, `["brief.question"]`)
- Test: `tests/backend/understanding/test_und_brief_naming.py`

**Interfaces:**
- Consumes: `Run` (Task 2); `Brief` and records (Task 8); `Understanding`, `Snapshot`; `u.labels`; `top_business_label`; `bm25_scores`, `text_words`, `norm_name`, `norm_ws`, `jaccard`.
- Produces:
  - Schemas: `CapVote{name: str, description: str, actors: list[str] = []}`, `EntityVote{items: list[{id, business_name, description}]}`, `PurposeVote{purpose: str, domain: str}`, `GlossVote{items: list[{term, meaning}]}`, `Answer{answer: str, quote: str = "", label: str = ""}`.
  - `PHRASINGS: tuple[str, str, str]` — three fixed instructions: `"Name the business capability these items serve."`, `"What business area do these items belong to? Give it a short name."`, `"Summarize, as a capability name and description, what users achieve with these items."`.
  - `capability_items(u, brief, cap) -> list[tuple[str, str, bool]]` — numbered evidence `(ref "E<n>", text, exact)` in this order: entries (`entry kind + top label`), entities (text `f"entity {name}: {top thing label or name}"`), up to 20 `ui.text` of its screens, up to 10 test names targeting its reach, purposes of the components of its handlers, `doc.existing` headings with word overlap; `exact` = the item's fact has `conf=="exact"`.
  - `async def name_capabilities(run, u, brief) -> None` — per capability, `settings.consensus_votes` calls `step="brief.capability"`, `temperature=0.2`; vote `v` uses items rotated left by `v·len//3` and `PHRASINGS[v % 3]`; prompt `SYSTEM You name one business capability of a software system from evidence. Use only the items. JSON only: {"name": ≤ 60 chars in {language}, "description": ≤ 400 chars, every sentence ends with at least one reference like [E1], "actors": ids from <actors>}.\nUSER <phrasing>…</phrasing><actors>id: name…</actors><items>` one line per item `[E1] text` `</items>`. Consensus (FA-BRF-12): words = `set(text_words(norm_name(name)))`; medoid = vote with the highest mean pairwise Jaccard (ties → lowest index); mean ≥ 0.4 → its name, else fallback name (Task 8 name) + `Unknown(kind="capability_naming", status="open", subject=cap.id)`. Description = the medoid's (or the first valid vote's) sentences kept by `verify_sentence`; `confirmed` when every referenced item is exact and another vote cites one of the same refs, else `inferred`; capability confidence = `inferred` if any kept sentence is inferred or naming fell back, else `confirmed`. Actors = ids named by ≥ 2 votes ∪ actors of `auth.permission` subjects on its entries' actions/screens/handlers.
  - `TECH_CLAIMS: dict[str, set[str]]` = `kafka, rabbitmq, activemq, sqs, pubsub → {messaging.producer, messaging.consumer}`; `redis, memcached → {config.value}`; `postgresql, postgres, mysql, oracle, sqlite, mongodb, sql server → {data.entity, data.column, data.table}`; `smtp, sendgrid → {notify.send}`; `elasticsearch, opensearch → {config.value}`.
  - `verify_sentence(sentence: str, refs: dict[str, Any], *, u: Understanding, cap: Capability | None) -> bool` — FA-BRF-20 (every `[E\d+]`/`[C\d+]` ref exists, at least one ref), FA-BRF-21 (PC-14: a word in `TECH_CLAIMS` needs a fact of a mapped kind or the name in some fact quote, case-insensitive), FA-BRF-22 (every integer not inside a ref must equal the number of referenced items, the number of entries of a referenced capability, or a number occurring in a referenced item's text), FA-BRF-23 (an entity name or component key's last segment occurring as a word must be in `cap.entities` or in the components of its entries' reach). `brief.stats["removed_sentences"]` counts failures (FA-BRF-24).
  - `async def name_entities(run, u, brief) -> None` — 15 entities per call per vote (`step="brief.entity"`), prompt lists `<entity id="Order" labels="Đơn hàng|order">` with columns and comments; `business_name` = first vote value whose `norm_name` is shared by ≥ 2 votes (original spelling of the first such vote), else top thing label, else name; `description` = first vote's description whose sentences survive `verify_sentence`.
  - `async def name_purpose(run, u, brief) -> None` — FA-BRF-14, votes on `step="brief.purpose"` with capability names/descriptions numbered `[C1…]` + repo summary; medoid rule on `purpose`; fallback `brief.purpose.text = repo_summary.purpose`, confidence `inferred`.
  - `async def build_glossary(run, u, brief) -> None` — PC-13 candidates, 20 per call, votes; meaning given by ≥ 2 votes (normalized) wins, else `Unknown(kind="abbreviation", status="open")` (not resolved in the experiment).
  - `raise_unknowns(u: Understanding, brief: Brief) -> None` — FA-BRF-30 kinds: `unresolved_contract` (unlinked consumes whose path contains `${` or a config key), `component_purpose` (degraded component summary, or last segment in `util, common, helper, misc, core, base, shared` with ≥ 10 files), `entity_meaning` (no label ≥ 0.5), `orphan_entry` (write entry, no label > 0.3 other than identifier, no entity), `state_gap` (enum value without incoming transition other than the initial state — initial = field default or column default; subject `Entity.field:VALUE`; and transitions without `from`), `ui_only_permission`, `truncated_flow` (entry truncated); report-only kinds get `status="report_only"`; `impact` = number of capabilities + entries referencing the subject; ids `unk-<kind>-<n>` in raise order.
  - `async def resolve_unknowns(run, u, snap, brief) -> None` — only kinds `unresolved_contract`, `component_purpose`, `capability_naming`, in descending impact, at most `settings.max_questions`; one call each (`step="brief.question"`) with labelled excerpts `<excerpt label="path:a-b">…</excerpt>`; excerpts: for `unresolved_contract` the variable name `X` (inside `${…}`) searched by BM25 over 7-line windows of files named `docker-compose*.yml, *.yaml, *.yml, application*.properties, *.env.example, values*.yaml` (top 5; `.env` files are never read); for `component_purpose` signatures of its top 10 callers by fan-in plus names of tests targeting it; for `capability_naming` all its labels. Answer accepted only if `norm_ws(quote)` occurs in `norm_ws(text of the excerpt with that label)` and the answer is not "not in the excerpts" (case-insensitive) → `status="resolved"`, `answer`, evidence `[label]`.
  - `make_digest(brief: Brief, max_tokens: int = 1500) -> str` — lines: `Purpose: …`, `Domain: …`, `Actors: a, b`, `Capabilities:` + `- CODE name: first sentence`, `Entities: business names`, `External systems: …`, `Open questions: N`; while over `max_tokens` drop the capability with the fewest entries.
  - `async def build_brief(run, u, snap) -> Brief` — `build_skeleton` → `name_capabilities` → `name_entities` → `name_purpose` → `build_glossary` → `raise_unknowns` → `resolve_unknowns` → `digest`.
  - ECHO entries (deterministic): `brief.capability` → name = text after `]` of the first item line that starts with `[E` and contains `entity`, else of `[E1]`, cut to 40 chars, description `"Handles {name} [E1]."`, actors `[]`; `brief.entity` → for each `<entity id="X" labels="a|b">` business name `a` (or `X`); `brief.purpose` → `{"purpose": "System purpose [C1].", "domain": "Domain [C1]."}`; `brief.glossary` → each term's meaning `"<term>"`; `brief.question` → `{"answer": "not in the excerpts"}`.

- [ ] **Step 1: Write the failing tests**

```python
async def test_consensus_fallback_and_unknown():          # AC-72
    run = Run.create(FakeLLM({"brief.capability": [
        '{"name": "Payroll", "description": "x [E1]."}', '{"name": "Weather", "description": "y [E1]."}',
        '{"name": "Chess", "description": "z [E1]."}']}))
    await name_capabilities(run, u, b)
    assert b.capabilities[0].name == "Đơn hàng"          # top thing label of Order
    assert [k.kind for k in b.unknowns] == ["capability_naming"]

async def test_consensus_two_matching_votes():
    run = Run.create(FakeLLM({"brief.capability": [
        '{"name": "Order management", "description": "Manages orders [E1]."}',
        '{"name": "Chess", "description": "z [E1]."}',
        '{"name": "order Management", "description": "Handles orders [E1]."}']}))
    await name_capabilities(run, u, b)
    assert b.capabilities[0].name == "Order management" and b.unknowns == []

async def test_kafka_claim_removed():                       # AC-71
    run = Run.create(FakeLLM({"brief.capability":
        '{"name": "Orders", "description": "Creates orders [E1]. It uses Kafka to publish events [E2]."}'}))
    await name_capabilities(run, u, b)                       # u has no messaging facts
    assert "Kafka" not in b.capabilities[0].description and b.stats["removed_sentences"] == 3   # one per vote

def test_verify_numbers_and_refs():
    assert not verify_sentence("It has 3 entry points [E1][E2].", refs2, u=u, cap=cap)
    assert verify_sentence("It has 2 entry points [E1][E2].", refs2, u=u, cap=cap)
    assert not verify_sentence("No reference here.", refs2, u=u, cap=cap)
    assert not verify_sentence("Bad ref [E9].", refs2, u=u, cap=cap)

async def test_entity_business_name_votes():
    run = Run.create(FakeLLM({"brief.entity": [
        '{"items": [{"id": "Order", "business_name": "Đơn hàng", "description": "d"}]}',
        '{"items": [{"id": "Order", "business_name": "đơn hàngs", "description": "d"}]}',
        '{"items": [{"id": "Order", "business_name": "Phiếu", "description": "d"}]}']}))
    await name_entities(run, u, b)
    assert b.entities[0].business_name == "Đơn hàng"

async def test_self_resolution_verified_quote():            # AC-73
    # snapshot has docker-compose.yml with line "      PAYMENT_URL: http://payment:8080" at line 5;
    # u has unlinked consumes POST "${payment.url}/charge"
    ok = '{"answer": "http://payment:8080", "quote": "PAYMENT_URL: http://payment:8080", "label": "docker-compose.yml:2-8"}'
    run = Run.create(FakeLLM({"brief.question": ok}))
    raise_unknowns(u, b); await resolve_unknowns(run, u, snap, b)
    k = [x for x in b.unknowns if x.kind == "unresolved_contract"][0]
    assert k.status == "resolved" and k.answer == "http://payment:8080"

async def test_self_resolution_bad_quote_stays_open():
    bad = '{"answer": "http://x", "quote": "PAYMENT_URL: http://x", "label": "docker-compose.yml:2-8"}'
    ...
    assert k.status == "open"

async def test_max_questions():
    # 25 component_purpose unknowns, Settings(max_questions=20)
    ...
    assert sum(1 for s, _, _ in fake.calls if s == "brief.question") == 20

def test_digest_cut():
    # brief with 200 capabilities of 1..200 entries and long names
    d = make_digest(b)
    assert tok(d) <= 1500 and "Open questions: " in d and caps_kept_have_most_entries(d)
```

(The `excerpt label` must cover the quoted line; choose `docker-compose.yml:2-8` by the 7-line window around line 5.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_brief_naming.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `brief_naming.py` and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

