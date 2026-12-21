"""Verify evidence from the actual approved script integration test."""
from __future__ import annotations

import hashlib
import json
import pathlib
import re


def pinned_image(image: object) -> bool:
    return isinstance(image, str) and bool(re.fullmatch(r"sha256:[0-9a-f]{64}", image))


def expected_output() -> dict:
    raw = b"validated-42\n"
    return {"path": "fixture.txt", "bytes": len(raw), "format": "txt", "valid": True,
            "validator": "builtin_text_validator", "sha256": hashlib.sha256(raw).hexdigest()}


def expected_receipt(run_id: str, candidate_sha256: str, image: str) -> dict:
    return {"schema_version": 1, "test": "skill_runtime::approved_script_exact_bytes",
            "run_id": run_id, "candidate_sha256": candidate_sha256.lower(), "image": image,
            "script": "scripts/emit.py", "output": expected_output()}


def verify_worker_receipt(path: pathlib.Path, run_id: str, candidate_sha256: str,
                          image: str | None = None) -> list[str]:
    try:
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 4096:
            return ["missing or invalid worker receipt file"]
        receipt = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError):
        return ["unreadable worker receipt"]
    if not isinstance(receipt, dict) or not pinned_image(receipt.get("image")):
        return ["missing pinned worker image"]
    if not isinstance(run_id, str) or not run_id.strip() or not isinstance(candidate_sha256, str) or not re.fullmatch(r"[a-fA-F0-9]{64}", candidate_sha256):
        return ["missing worker run or candidate identity"]
    expected = expected_receipt(run_id, candidate_sha256, receipt["image"] if image is None else image)
    if json.dumps(receipt, sort_keys=True) != json.dumps(expected, sort_keys=True):
        return ["worker receipt does not match run, candidate, image, or validated fixture"]
    return []
