### Task 7: Business labels (FA §2)

`difficulty: normal` — weights and hops are fixed by FA-LBL-01..05 and PC-10.
Checks covered: AC-70 (synthetic part; the fixture part is in Task 11).

**Files:**
- Create: `api/services/wiki/understanding/labels.py`
- Test: `tests/backend/understanding/test_und_labels.py`

**Interfaces:**
- Consumes: `Understanding`, `Fact`, `Label` (Task 1); `ident_words`, `jaccard`, `norm_name`.
- Produces:
  - `node_of(f: Fact) -> str` = `f.id`.
  - `text_for_key(u: Understanding, key: str, language: str) -> tuple[str, str] | None` — `(text, lang)` of the `ui.text` (i18n) whose `attrs.key == key`, preferring `lang == language`, then the default locale (`en`, else `default`), then the first by path.
  - `compute_labels(u: Understanding, *, language: str = "en") -> dict[str, list[Label]]`:
    1. Seeds (FA-LBL-01, `origin` = weight): `ui.action` with `label_key`/`label` → operation 1.0 on the action; `ui.text` role `title` bound to a screen → thing 1.0 on `ui.screen:<screen>`; `ui.field` `label_key`/`label` → thing 1.0 on the field; `data.column.attrs.comment` → thing 0.9 on the column; `data.table.attrs.comment` → thing 0.9 on the `data.entity` whose `attrs.table` equals the table key; `rule.guard.attrs.message` → operation 0.7 on the guard; `ui.message` text (resolved via `text_for_key`) → operation 0.7 on its `fn`; `test.case` name (`" ".join(words)`) → operation 0.6 on each target; `doc.existing` heading with `jaccard(text_words(heading), ident_words(node name)) ≥ 0.5` → 0.4 on that function/entity; identifier label `" ".join(ident_words(name))`, weight 0.3, on every function (operation) and `data.entity` (thing), `lang=""`.
    2. Operation propagation: from each `ui.action` seed, hop 1 to its handler (`resolve_action_handler`), then BFS over call + link edges; weight × 0.7 per hop, at most 4 hops; the action seed id is recorded per reached node.
    3. Thing propagation: field label → `data.column` whose last name segment has the same `"".join(ident_words(…))` (`customer_name` ≡ `customerName`), weight × 0.49; screen title → the entity with the largest summed weight in `entities` of the screen's entries, × 0.7.
    4. Same text reaching a node through several paths: `1 − Π(1 − wᵢ)`; `sources` = union of seed ids.
    5. A function reached by operation labels from more than 5 distinct actions keeps only its identifier label.
    6. Per node keep the top 3 non-identifier labels by `(−origin, −score, text)` (FA-LBL-05 v1.1), then append the identifier label when the node has one (it takes no place among the 3); scores rounded to 4 decimals.
  - `top_business_label(labels: list[Label]) -> Label | None` (PC-10).

- [ ] **Step 1: Write the failing tests**

```python
def test_operation_label_four_hops():
    # u: i18n ui.text key ORDER.APPROVE "Duyệt đơn" (vi); action S#approve (label_key ORDER.APPROVE, handler approve)
    # functions S.approve -> Api.approve -(link)-> Ctl.approve -> Svc.approve -> Repo.mark
    ...
    lab = compute_labels(u, language="vi")
    svc = {l.text: l for l in lab[SVC]}
    assert svc["Duyệt đơn"].score == 0.2401 and svc["Duyệt đơn"].cls == "operation"
    assert "Duyệt đơn" in {l.text for l in lab[CTL]}
    assert "Duyệt đơn" not in {l.text for l in lab.get(REPO, [])}

def test_shared_helper_keeps_identifier_only():
    # 6 actions A1..A6 (labels L1..L6) with handlers H1..H6 all calling helper "formatMoney"
    ...
    assert [l.text for l in lab[HELPER]] == ["format money"]

def test_paths_combine():
    # same action reaches node N via a 2-hop path (0.49) and a 3-hop path (0.343)
    ...
    assert {l.text: l.score for l in lab[N]}["Duyệt đơn"] == 0.6649

def test_thing_labels():
    # data.table orders comment "Đơn hàng"; entity Order table orders; column orders.customer_name comment "Tên khách hàng";
    # ui.field customerName label_key ORDER.CUSTOMER_NAME ("Tên khách hàng")
    ...
    assert ("Đơn hàng", 0.9) in {(l.text, l.score) for l in lab["data.entity:Order"]}
    col = {l.text: l.score for l in lab["data.column:orders.customer_name"]}
    assert col["Tên khách hàng"] == 0.949   # comment 0.9 and field label 1.0 × 0.49 → 1 − 0.1 × 0.51
```


```python
def test_test_and_guard_labels():
    # test.case shouldRejectWhenStockEmpty targets Svc.approve; guard with message "Insufficient stock" in Svc.approve
    ...
    assert ("should reject when stock empty", 0.6) in {(l.text, l.score) for l in lab[SVC]}
    assert "should reject when stock empty" not in {l.text for l in lab.get(REPO, [])}   # not propagated
    assert lab[GUARD_ID][0].text == "Insufficient stock" and "Insufficient stock" not in {l.text for l in lab[SVC]}

def test_top_business_label():
    labs = [Label(text="approve", cls="operation", score=0.3, origin=0.3, sources=[]),
            Label(text="should reject", cls="operation", score=0.6, origin=0.6, sources=[]),
            Label(text="Duyệt đơn", cls="operation", score=0.24, origin=1.0, sources=[])]
    assert top_business_label(labs).text == "Duyệt đơn"
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_labels.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `labels.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

