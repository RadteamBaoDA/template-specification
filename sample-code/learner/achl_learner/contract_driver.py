"""Learner side of the ACHL contract driver (stdlib only).

Reads JSONL jobs {"id", "op", "input"} on stdin, writes one {"id", "result"} line each. Only numbers, enums and
opaque ids leave the process (AR-1): a failing job answers {"error": "JOB_FAILED"} with no message.
"""
import json
import sys

from . import qualify, study_arms


def _qualification(inp):
    out = qualify.decide_evidence(inp)
    out["evaluationId"] = qualify.new_evaluation_id()
    return out


_OPS = {"qualification_case": _qualification, "study_arms": study_arms.run}


def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        job = json.loads(line)
        try:
            result = _OPS[job["op"]](job.get("input") or {})
        except Exception:
            result = {"error": "JOB_FAILED"}
        sys.stdout.write(json.dumps({"id": job["id"], "result": result}) + "\n")


if __name__ == "__main__":
    main()
