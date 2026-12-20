"""Diagnostic self-grade for lab_smoke.py in the pinned Harvey LAB environment."""
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import openai

sys.path.insert(0, str(Path.cwd()))
from evaluation.judge import Judge, _VERDICT_SCHEMA
from evaluation.scoring import score_rubric


class LocalJudge(Judge):
    def __init__(self):
        self.model = "qwen3-4b-instruct-2507"
        self.client = openai.OpenAI(base_url="http://host.docker.internal:1234/v1",
                                    api_key="local", timeout=90, max_retries=1)

    def evaluate(self, prompt_template, variables, temperature=0.0):
        output = variables["agent_output"]
        if "(error reading " in output or "(File not found:" in output or len(output) < 500:
            raise ValueError("Missing or unreadable memo")
        result = self.client.chat.completions.create(
            model=self.model, temperature=temperature, max_tokens=600,
            messages=[{"role": "user", "content": prompt_template.format(**variables)}],
            response_format={"type": "json_schema", "json_schema": {
                "name": "verdict", "strict": True, "schema": _VERDICT_SCHEMA}})
        choice = result.choices[0]
        if choice.finish_reason != "stop":
            raise ValueError("Incomplete verdict")
        verdict = json.loads(choice.message.content)
        if verdict["verdict"] not in ("pass", "fail") or not isinstance(verdict["reasoning"], str):
            raise ValueError("Invalid verdict")
        print(verdict["verdict"], flush=True)
        return verdict


def main():
    report = Path("/report")
    run = json.loads((report / "rust-lab.json").read_bytes())
    task = "antitrust-competition/analyze-antitrust-hsr-strategy"
    filename = "antitrust-risk-memo.docx"
    memo = (report / filename).read_bytes()
    if run["task"] != task or hashlib.sha256(memo).hexdigest() != run["sha256"]:
        raise ValueError("Task or memo mismatch")
    data = json.loads((Path("tasks") / task / "task.json").read_bytes())
    judge = LocalJudge()
    with TemporaryDirectory() as root:
        output = Path(root) / "output"
        output.mkdir()
        (output / filename).write_bytes(memo)
        score = score_rubric(data["criteria"], root, judge, data["title"], parallel=2)
    total = len(score.criteria_results)
    passed = sum(c["verdict"] == "pass" for c in score.criteria_results)
    summary = dict(task=task, sha256=run["sha256"], official=False, solver=run["model"],
                   judge=judge.model, passed=passed, total=total, score=score.score)
    print(summary)
    with (report / "local-rubric.json").open("x") as file:
        json.dump({**summary, **score.to_dict()}, file, indent=2)


if __name__ == "__main__":
    main()
