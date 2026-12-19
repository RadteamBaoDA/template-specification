"""Shared study and fixture data for the container tests (no real content, no keys)."""
TOKEN = "test-token"
STUDY = {
    "studyId": "study-1",
    "family": "office",
    "profile": "local",
    "devFixtureIds": ["d1", "d2"],
    "holdoutFixtureIds": ["h1", "h2"],
    "parentRelease": {
        "digest": "sha256:parent",
        "items": [
            {"id": "office-base", "kind": "prompt", "text": "base prompt\n"},
            {"id": "workbook-enumerate@1", "kind": "skill", "text": "# enumerate\n"},
        ],
    },
    # approved catalog skills of the family that the parent does not carry (ids + digests + the approved text)
    "alternateItems": [{"id": "workbook-reconcile@1", "kind": "skill", "text": "# reconcile\n"}],
    # the parent's tool lists (fixed names only)
    "parentRelease_tools": None,
    "budgetUsd": 5.0,
}
STUDY["parentRelease"]["tools"] = {"active": ["run", "read_file", "write_file", "browse"], "deferred": []}
del STUDY["parentRelease_tools"]


def _fixture(fid, split, group):
    row = {"id": fid, "split": split, "family": "office", "group": group,
           "prompt": "Sum the amounts in ledger.csv.",
           "inputs": {"ledger.csv": "amount\n1\n-2\n"}}
    if split == "dev":
        row["checkTemplate"] = {"kind": "dev-only"}
        row["requiredChecks"] = ["code.boundary"]
    return row


FIXTURES = [
    _fixture("d1", "dev", "g-a"),
    _fixture("d2", "dev", "g-b"),
    _fixture("h1", "holdout", "g-c"),
    _fixture("h2", "holdout", "g-d"),
]
