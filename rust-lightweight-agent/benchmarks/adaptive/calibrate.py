"""Exercise pinned business contracts through the Rust CLI with a loopback model."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from run import BINARY

PACK = Path(__file__).resolve().with_name("business-v1.json")
CASES = [
    ("professional", {"sales.csv": "status,amount,refund\nok,10,0\ncancelled,42,0\nok,20,2"},
     {"net": 28}),
    ("legal", {
        "contract.json": [dict(id="base", entity="Acme", field="notice",
                               effectiveDate="2025-02-01", value=30)],
        "amendment.json": [dict(id="current", entity="Acme", field="notice",
                                effectiveDate="2026-01-01", supersedes="base", value=60)],
    }, {"clause": "current", "notice": 60}),
    ("office", {"rows.csv": "sheet,kind,amount\nA,detail,20\nA,total,20\nB,detail,3"},
     {"sheets": 2, "total": 23}),
    ("web", {"before.json": {"quantity": 11}, "after.json": {"quantity": 4}}, {"change": -7}),
    ("code", {"results.json": [{"status": "failed"}, {"status": "passed"}]}, {"tests": 2, "failures": 1}),
]


class Model(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if any(m["role"] == "tool" for m in data["messages"]):
            delta, finish = {"content": json.dumps(self.server.answer)}, "stop"
        else:
            calls = [dict(index=i, id=f"read{i}", type="function",
                          function=dict(name="read", arguments=json.dumps(dict(path=path))))
                     for i, path in enumerate(self.server.files)]
            delta, finish = {"tool_calls": calls}, "tool_calls"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for part, reason in [(delta, None), ({}, finish)]:
            frame = dict(choices=[dict(delta=part, finish_reason=reason)])
            self.wfile.write(("data: " + json.dumps(frame) + "\n\n").encode())
        self.wfile.write(b"data: [DONE]\n\n")


def run_case(binary, server, pin, family, files, answer):
    server.files, server.answer = files, answer
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        for name, value in files.items():
            (work / name).write_text(value if isinstance(value, str) else json.dumps(value), encoding="utf-8")
        env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "PATH") if k in os.environ}
        env.update(HOME=tmp, USERPROFILE=tmp, TEMP=tmp, TMP=tmp)
        cmd = [binary, "run", "--api-url", f"http://127.0.0.1:{server.server_port}/v1",
               "--model", "mock", "--format", "jsonl", "--tools", "read", "--no-shell",
               "--no-mcp", "--no-instructions", "--no-skills", "--agent-dir", work / "config",
               "--adaptive", family, "--adaptive-catalog", PACK, "--adaptive-sha256", pin,
               "--max-repair-attempts", "0", "--no-retry", "Read " + " and ".join(files) + " and output JSON."]
        result = subprocess.run(cmd, capture_output=True, cwd=tmp, env=env, timeout=15, stdin=subprocess.DEVNULL)
        events = (json.loads(line) for line in result.stdout.splitlines() if line.strip())
        metrics = next((v["semantic"] for v in events if v.get("type") == "adaptive_metrics"), {})
        return result.returncode, metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()
    pin = hashlib.sha256(PACK.read_bytes()).hexdigest()
    rows = []
    with ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for family, files, correct in CASES:
                cases = [("valid", correct, None)]
                for key in correct:
                    wrong = "obsolete" if isinstance(correct[key], str) else 1000
                    cases.append(("wrong_" + key, {**correct, key: wrong}, "BUSINESS_RULE_FAILED"))
                    if isinstance(correct[key], str):
                        cases.append(("mistyped_" + key, {**correct, key: 1000}, "RULE_UNKNOWN"))
                    cases.append(("missing_" + key, {k: v for k, v in correct.items() if k != key}, "RULE_UNKNOWN"))
                for name, answer, expected in cases:
                    status, metrics = run_case(binary, server, pin, family, files, answer)
                    passed = ((status == 0) == (expected is None)
                              and metrics.get("hardGatesPassed") is (expected is None)
                              and (expected is None or expected in metrics.get("failureCodes", [])))
                    rows.append(dict(family=family, case=name, passed=passed, expected=expected,
                                     codes=metrics.get("failureCodes", [])))
        finally:
            server.shutdown()
    passed = sum(row["passed"] for row in rows)
    report = dict(official=False, provider="scripted", catalog_sha256=pin,
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  passed=passed, total=len(rows), rows=rows)
    print(f"Business contracts {passed}/{len(rows)}")
    if args.output:
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return int(passed != len(rows))


if __name__ == "__main__":
    raise SystemExit(main())
