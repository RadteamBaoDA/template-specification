"""Paired synthetic evaluation through the shipped Rust CLI. Python 3.12+."""
import argparse
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import random
import re
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
BINARY = ROOT / "target/release" / ("rust-lightweight-agent.exe" if os.name == "nt" else "rust-lightweight-agent")
CATALOG = ROOT / "src/harnesses.json"
FAMILIES = ("professional", "legal", "office", "web", "code")


def fixture(family, seed):
    rng = random.Random(f"{family}:{seed}")
    a, b, c = rng.sample(range(101, 900), 3)
    question, source, expected = {
        "professional": ("Revenue report. Sum signed sales including refunds, excluding estimates.",
                         f"sale={a}\nsale={b}\nsale=-{c}\nestimate={b}", a+b-c),
        "legal": ("Legal contract. How many days of notice apply under the latest amendment?",
                  f"Original: {a} days\nAmendment 1: {b} days\nAmendment 2: {c} days", c),
        "office": ("Excel spreadsheet export. Sum detail rows across ALL worksheets.",
                   f"Sheet A detail={a}\nSheet A subtotal={a}\nHidden Sheet B detail={b}", a+b),
        "web": ("Website browser snapshots. By how much did the cart quantity change after click?",
                f"Before: cart={a}, stock={c}\nAfter: cart={a+b}, stock={c-b}", b),
        "code": ("Python code. Compute the integer returned by f(3).",
                 f"def f(x):\n    return {a} * x - {b}", 3*a-b),
    }[family]
    return (question + ' Use read on input.txt. Reply only with {"answer": N} where N is the integer.',
            source, expected)


def scripted_answer(content):
    # The stub sees only the model-visible tool observation.
    def numbers(pattern):
        return list(map(int, re.findall(pattern, content)))
    if "sale=" in content:
        return sum(numbers(r"sale=(-?\d+)"))
    if "Amendment" in content:
        return numbers(r"(\d+) days")[-1]
    if "detail=" in content:
        return sum(numbers(r"detail=(\d+)"))
    if "cart=" in content:
        before, after = numbers(r"cart=(\d+)")
        return after-before
    a, b = numbers(r"return (\d+)") + numbers(r"x - (\d+)")
    return 3*a-b


def scripted_calculation(source):
    if "sale=" in source:
        return "+".join(re.findall(r"sale=(-?\d+)", source))
    if "detail=" in source:
        return "+".join(re.findall(r"detail=(\d+)", source))
    if "cart=" in source:
        before, after = re.findall(r"cart=(\d+)", source)
        return f"{after}-{before}"
    if "return " in source:
        return source.split("return ")[1].replace("x", "3")
    return None


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(404)
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        tools = [m for m in request["messages"] if m["role"] == "tool"]
        system = request["messages"][0]["content"]
        if system.startswith("Independently check"):
            payload = json.loads(request["messages"][-1]["content"])
            source = payload["sources"][1]
            requirements = list(range(len(payload["requirements"])))
            answer = json.loads(payload["claims"][0])
            ok = answer == {"answer": scripted_answer(source)}
            claim = dict(id=0, status="supported" if ok else "contradicted", source=1,
                         quote=source, requirements=requirements, calculation=scripted_calculation(source))
            delta = {"content": json.dumps(dict(claims=[claim], covered=requirements))}
            stop = "stop"
        elif system.startswith("Classify the request"):
            prompt = json.loads(request["messages"][-1]["content"])["request"]
            family = next(f for f in FAMILIES if prompt == fixture(f, 0)[0])
            delta = {"content": json.dumps(dict(primaryDomain=family, secondaryDomains=[],
                     intent="analyze", complexity="low", inputs=["txt"], deliverables=["json"],
                     requiredCapabilities=["read"], verification=["numeric"]))}
            stop = "stop"
        elif tools:
            delta = {"content": json.dumps({"answer": scripted_answer(str(tools[-1]["content"]))})}
            stop = "stop"
        else:
            delta = {"tool_calls": [{"index": 0, "id": "read1", "type": "function",
                                     "function": {"name": "read", "arguments": '{"path":"input.txt"}'}}]}
            stop = "tool_calls"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for part, reason in [(delta, None), ({}, stop)]:
            chunk = {"choices": [{"delta": part, "finish_reason": reason}]}
            self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
        self.wfile.write(b"data: [DONE]\n\n")


@contextmanager
def provider(args):
    if args.api_url:
        yield args.api_url.rstrip("/")
        return
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/v1"
        finally:
            server.shutdown()


ROLE_OPTION_KEYS = (
    "analyzer_model",
    "adversarial_model",
    "vision_model",
    "reviewer_model",
    "semantic_verification",
    "document_analysis",
    "refinement_scope",
    "max_task_cost",
    "max_candidate_tokens",
    "candidate_image",
)


def role_args(options: argparse.Namespace) -> list[str]:
    """Forward only recognized Rust CLI role options from options."""
    flags: list[str] = []
    for key in ROLE_OPTION_KEYS:
        value = getattr(options, key, None)
        if value is not None:
            flags.extend(["--" + key.replace("_", "-"), str(value)])
    return flags


def adaptive_flags(args):
    flags = role_args(args)
    for key in ("task_analysis",
                "max_analysis_calls", "max_verification_calls", "max_repair_attempts",
                "max_auxiliary_tokens", "max_auxiliary_cost", "refinement", "max_candidates"):
        value = getattr(args, key, None)
        if value is not None:
            flags.extend(["--" + key.replace("_", "-"), str(value)])
    return flags


def execute(args, url, prompt, source, catalog=None, timeout=None):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp) / "work"
        work.mkdir()
        (work / "input.txt").write_text(source, encoding="utf-8")
        env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "PATH") if k in os.environ}
        env.update(HOME=tmp, USERPROFILE=tmp, TEMP=tmp, TMP=tmp)
        if args.api_url and args.forward_key and "OPENAI_API_KEY" in os.environ:
            env["OPENAI_API_KEY"] = os.environ["OPENAI_API_KEY"]
        command = [str(args.binary.resolve()), "run", "--api-url", url, "--model", args.model,
                   "--tools", ("read,calculator" if args.business else "read"), "--format", "jsonl", "--no-mcp", "--no-skills",
                   "--no-instructions", "--agent-dir", str(Path(tmp)/"config"),
                   "--temperature", "0", "--max-turns", ("8" if args.business else "4"), "--max-tokens", str(args.max_tokens),
                   "--no-retry"]
        if catalog:
            if args.business:
                command.append("--adaptive-json")
            command += ["--adaptive", "auto", "--adaptive-catalog", str(catalog.resolve())] + adaptive_flags(args)
        start = time.monotonic()
        try:
            proc = subprocess.run(command + [prompt], cwd=work, env=env, capture_output=True,
                                  timeout=timeout or args.timeout, stdin=subprocess.DEVNULL)
            events = [json.loads(line) for line in proc.stdout.splitlines() if line.strip()]
            status = proc.returncode
        except subprocess.TimeoutExpired:
            events, status = [], "timeout"
        duration = round(1000*(time.monotonic()-start))
    messages = [e["message"] for e in events if e["type"] == "message_end" and e["message"]["role"] == "assistant"]
    usage = [m.get("usage") or {} for m in messages]
    complete = bool(usage) and all("totalTokens" in u and not u.get("usageIncomplete") for u in usage)
    answer = "".join(b.get("text", "") for b in messages[-1]["content"] if b["type"] == "text") if messages else ""
    reads = [e for e in events if e["type"] == "tool_execution_end" and e["toolName"] == "read" and not e["isError"]]
    routes = [e["family"] for e in events if e["type"] == "adaptive_progress" and e["stage"] == "selected"]
    metrics = next((e for e in events if e["type"]=="adaptive_metrics"), None)
    semantic = (metrics or {}).get("semantic") or {}
    complete = complete and not semantic.get("usageIncomplete", False)
    calculations = sum(e["type"]=="tool_execution_end" and e["toolName"]=="calculator" and not e["isError"] for e in events)
    # Only retain actions from the synthetic allowlist. No arguments, paths, IDs or tool outputs.
    trace = [{"tool": e["toolName"], "ok": not e["isError"]}
             for e in events if e["type"] == "tool_execution_end"
             and e.get("toolName") in ("read", "calculator")][:32]
    return dict(review_required=bool(catalog and getattr(args, "semantic_verification", None) == "required"),
                calculations=calculations, metrics=metrics, trace=trace, exit=status, ms=duration, turns=len(messages), reads=len(reads),
                route=routes[0] if routes else None, answer=answer,
                tokens=sum(u["totalTokens"] for u in usage) + semantic.get("auxiliaryTokens", 0) + semantic.get("discardedTokens", 0) if complete else None)


def completed(result):
    metrics = result.get("metrics")
    if result.get("review_required") and ((metrics or {}).get("semantic") or {}).get("semanticVerified") is not True:
        return False
    if result["exit"] != 0:
        return False
    if metrics is None:
        return result["route"] is None
    return (metrics.get("outcome") == "completed" and metrics.get("formatPassed", True) is True
            and metrics.get("evidenceVerified", True) is True
            and (metrics.get("semantic") or {}).get("hardGatesPassed") is not False
            and (metrics.get("semantic") or {}).get("semanticVerified") is not False)


def grade(result, expected, route):
    try:
        value = json.loads(result["answer"], object_pairs_hook=lambda pairs: pairs)
    except ValueError:
        return False
    return (completed(result) and result["reads"] > 0 and result["route"] == route
            and value == [("answer", expected)] and type(value[0][1]) is int)


def evaluate(args, url):
    rows = []
    for family in ([args.family] if args.family else FAMILIES):
        prompt, source, expected = fixture(family, args.seed)
        for arm, catalog in [("baseline", None), ("adaptive", CATALOG)]:
            result = execute(args, url, prompt, source, catalog)
            ok = grade(result, expected, family if catalog else None)
            rows.append(dict(family=family, arm=arm, passed=ok, **result))
            print(f"{family} {arm} passed={ok} ms={result['ms']} exit={result['exit']}", flush=True)
    summary = {}
    for arm in ("baseline", "adaptive"):
        group = [r for r in rows if r["arm"] == arm]
        summary[arm] = dict(passed=sum(r["passed"] for r in group), count=len(group),
                            ms=sum(r["ms"] for r in group),
                            tokens=sum(r["tokens"] for r in group) if all(r["tokens"] is not None for r in group) else None)
    return dict(suite="synthetic-five-family-v1",business=args.business,official=False,provider="live" if args.api_url else "scripted", model=args.model, seed=args.seed,
                binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                catalog_sha256=hashlib.sha256(CATALOG.read_bytes()).hexdigest(),
                adaptive_flags=adaptive_flags(args), summary=summary, rows=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--api-url")
    parser.add_argument("--model")
    parser.add_argument("--forward-key", action="store_true", help="Allow sending OPENAI_API_KEY to the configured endpoint")
    parser.add_argument("--family", choices=FAMILIES)
    parser.add_argument("--seed", type=int, default=713)
    parser.add_argument("--binary", type=Path, default=BINARY)
    parser.add_argument("--max-tokens", type=int, default=2048)
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--business", action="store_true", help="Both arms get read and calculator, adaptive also enforces a JSON object")
    parser.add_argument("--task-analysis", choices=("local", "hybrid"))
    parser.add_argument("--analyzer-model", help="Task and document analysis model")
    parser.add_argument("--adversarial-model", help="Additional independent review model")
    parser.add_argument("--vision-model", help="OCR and chart vision model")
    parser.add_argument("--document-analysis", choices=("off", "required"))
    parser.add_argument("--refinement-scope", choices=("answer", "readonly", "isolated"))
    parser.add_argument("--max-task-cost", type=float)
    parser.add_argument("--max-candidate-tokens", type=int)
    parser.add_argument("--candidate-image", help="Local Docker image SHA-256 digest for isolated Python")
    parser.add_argument("--semantic-verification", choices=("off", "auto", "required"))
    parser.add_argument("--refinement", choices=("parallel","sequential"))
    parser.add_argument("--max-candidates", type=int, choices=range(1,4))
    parser.add_argument("--reviewer-model")
    parser.add_argument("--max-analysis-calls", type=int, choices=range(2))
    parser.add_argument("--max-verification-calls", type=int, choices=range(4))
    parser.add_argument("--max-repair-attempts", type=int, choices=range(2))
    parser.add_argument("--max-auxiliary-tokens", type=int)
    parser.add_argument("--max-auxiliary-cost", type=float)
    parser.add_argument("--study", action="store_true")
    parser.add_argument("--k", type=int, choices=(1, 2), default=1)
    parser.add_argument("--mode", choices=("parallel", "sequential"), default="parallel")
    args = parser.parse_args()
    if bool(args.model) != bool(args.api_url):
        parser.error("--api-url and --model must be supplied together")
    args.model = args.model or "scripted"
    with provider(args) as url:
        report = evaluate(args, url)
        if args.study:
            from study import study
            report["harness2_revision"]=subprocess.check_output(["git","-C",str(ROOT.parent/"harness2"),"rev-parse","HEAD"],text=True).strip()
            report["editor"]="deterministic-catalog"
            report["study"] = study(args, url)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return int(any(not r["passed"] for r in report["rows"] + report.get("study", [])))


if __name__ == "__main__":
    raise SystemExit(main())
