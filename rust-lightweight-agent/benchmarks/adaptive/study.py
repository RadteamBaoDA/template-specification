"""Offline Harness² adapter. The upstream checkout stays read-only."""
from dataclasses import replace
import hashlib
import json
import re
from collections import Counter
from pathlib import Path
import sys
import tempfile

from run import ROOT, CATALOG, FAMILIES, completed, execute, fixture, grade

# Harness² imports fcntl only for the per-task summary file. On Windows,
# use a byte-range lock on the same lock file for this standalone runner.
if sys.platform == "win32":
    import msvcrt
    from types import SimpleNamespace

    def lock_summary(file, operation):
        file.seek(0)
        msvcrt.locking(file.fileno(), operation, 1)

    sys.modules.setdefault("fcntl", SimpleNamespace(flock=lock_summary, LOCK_EX=msvcrt.LK_LOCK,
                                                    LOCK_UN=msvcrt.LK_UNLCK))

sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT.parent / "harness2"))
from harness2.core import tree
from harness2.core.proposer import Proposer, Reply
from harness2.core.schedule import mode_token, run_task
from harness2.core.spec import BenchPrompts, BenchSpec, ChannelSpec
from harness2.substrate.base import Install, RunRequest, Substrate
from harness2.substrate.opencode import OPENCODE_SURFACE

PROMPT = "systemprompt.md"
GENERAL = ("Read the source before calculating.", "Check the JSON shape before returning.")
DOMAIN = {
    "professional": ("Separate actuals and forecasts.", "Preserve transaction signs."),
    "legal": ("Order the amendments by effective sequence.", "Check which clause supersedes earlier terms."),
    "office": ("Enumerate hidden worksheets.", "Distinguish derived rows from inputs."),
    "web": ("Compare the target field across snapshots.", "Ignore unrelated page changes."),
    "code": ("Substitute the argument into the expression.", "Check operator precedence."),
}


def source_value(family, question, source):
    """Independent checks only for the public formats of synthetic-five-family-v1.

    This reads neither a grader nor a reference answer. Never execute source text.
    """
    lines = source.splitlines()
    if family == "professional" and lines and all(re.fullmatch(r"(sale|estimate)=-?\d+", s) for s in lines):
        sales = [int(s.partition("=")[2]) for s in lines if s.startswith("sale=")]
        return sum(sales) if sales else None
    if family == "office" and lines and all(re.fullmatch(r"(?:Hidden )?Sheet \w+ (detail|subtotal)=-?\d+", s) for s in lines):
        values = [int(s.partition("=")[2]) for s in lines if " detail=" in s]
        return sum(values) if values else None
    if family == "legal":
        amendments = re.findall(r"^Amendment (\d+): (\d+) days$", source, re.M)
        if amendments:
            return max((int(number), int(days)) for number, days in amendments)[1]
    if family == "web":
        snapshots = re.fullmatch(r"Before: cart=(\d+), stock=-?\d+\nAfter: cart=(\d+), stock=-?\d+", source)
        if snapshots:
            return int(snapshots[2]) - int(snapshots[1])
    if family == "code":
        func = re.fullmatch(r"def (\w+)\((\w+)\):\n +return (-?\d+) \* \2 ([+-]) (\d+)", source)
        if func and (call := re.search(r"\b" + re.escape(func[1]) + r"\((-?\d+)\)", question)):
            return int(func[3]) * int(call[1]) + int(func[4] + func[5])
    return None


def choose_candidate(context, family):
    target = source_value(family, (context / "task.md").read_text(encoding="utf-8"),
                          (context / "source/input.txt").read_text(encoding="utf-8"))
    values = {}
    for path in sorted((context / "candidates").glob("*.md")):
        raw = path.read_text(encoding="utf-8").partition("-->")[2]
        try:
            pairs = json.loads(raw, object_pairs_hook=list)
        except (ValueError, RecursionError):
            pairs = None
        value = None
        if isinstance(pairs, list) and len(pairs) == 1 and isinstance(pairs[0], tuple):
            key, number = pairs[0]
            if key == "answer" and type(number) is int:
                value = number
        values[path.stem] = value
    votes = Counter(values.values())
    def score(candidate):
        value = values[candidate]
        return (target is not None and value == target, value is not None, votes[value])
    choice = max(values, key=score)
    return choice, score(choice)[0]


class Editor(Proposer):
    """Deterministic policy. Only static instructions can enter the catalog."""

    def call(self, mission, context_dir, label, **kwargs):
        context = Path(context_dir)
        workspace = None
        if label.startswith("select."):
            chosen, self.source_match = choose_candidate(context, self.family)
            why = "Source check passed" if self.source_match else "Unverified fallback by format and votes"
            text = f"<why>{why}</why>\n```choice\n{chosen}\n```"
        elif label.startswith("experience."):
            text = "NO_ENTRY"
        else:
            workspace = context / "harness"
            path = workspace / PROMPT
            stage = label.split(".")[0]
            index = int(stage[-1])-1
            lines = path.read_text(encoding="utf-8").splitlines()
            if stage.startswith(("inv", "dom")):
                lines.append((GENERAL if stage.startswith("inv") else DOMAIN[self.family])[index])
            else:
                # Combine only instructions backed by a read and a nonempty delivery.
                probes = sorted((context / "pool").iterdir())
                for probe in (reversed(probes) if index else probes):
                    trajectory = (probe / "rollout.md").read_text(encoding="utf-8")
                    if "[ACTION] read ok" in trajectory and "[OBSERVATION] completed" in trajectory:
                        lines.extend((probe / "harness" / PROMPT).read_text(encoding="utf-8").splitlines())
                lines.append("Verify the requested field against the source.")
            path.write_text("\n".join(dict.fromkeys(lines)), encoding="utf-8")
            text = f"<notes>Applied {stage} guidance.</notes>"
        reply = Reply(label=label, text=text, ok=True, attempts=1, workspace=workspace)
        self._calls.append(reply)
        return reply


class RustAgentSubstrate:
    name = "rust"

    def __init__(self, root, binary, launcher):
        self.root, self.binary, self.launcher = root, binary, launcher

    def surface(self):
        # Upstream core.prompts recognizes only two surface dialects.
        return replace(OPENCODE_SURFACE, always_on=(PROMPT,), plugin_dir=None, stubs=())

    def preflight(self):
        if not self.binary.is_file():
            raise RuntimeError(f"Missing Rust binary {self.binary}")

    def materialise(self, tree_dir, spec, ctx):
        workflow = (tree_dir / PROMPT).read_text(encoding="utf-8")
        digest = hashlib.sha256(workflow.encode()).hexdigest()
        staging = Path(tempfile.mkdtemp(dir=self.root))
        catalog = json.loads(CATALOG.read_bytes())
        catalog[ctx["family"]]["workflow"] = workflow
        (staging / "catalog.json").write_text(json.dumps(catalog), encoding="utf-8")
        return Install(staging, digest)

    def execute(self, task_ref, install, run_ids, timeout):
        return self.launcher(RunRequest(task_ref, tuple(run_ids), timeout), install)

    def read_trajectory(self, stream_path, *, obs_trunc, max_chars, args_trunc=400):
        result = json.loads(stream_path.read_bytes())
        lines = []
        for step in result.get("trace", [])[:32]:
            if step.get("tool") in ("read", "calculator"):
                status = "ok" if step.get("ok") is True else "failed"
                lines.append(f"[ACTION] {step['tool']} {status}")
        metrics = result.get("metrics") or {}
        outcome = metrics.get("outcome")
        if outcome not in ("completed", "incomplete", "cancelled", "capacity", "turn_limit", "failed"):
            outcome = "unknown"
        lines.append("[OBSERVATION] " + outcome[:obs_trunc])
        return "\n".join(lines)[:max_chars]


class Adapter:
    def __init__(self, args, url, root, family):
        self.args, self.url, self.root, self.family = args, url, root, family
        self.substrate = RustAgentSubstrate(root, args.binary, self.launch)
        if not isinstance(self.substrate, Substrate):
            raise TypeError("Incompatible Harness² Substrate protocol")
        self.substrate.preflight()
        channel = ChannelSpec("opencode", "local/scripted")
        self.spec = BenchSpec(name="synthetic", runs_root=root/"runs", install_mode="workspace_config",
                              prompts=BenchPrompts(work=family), channels={"proposer": channel, "selector": channel},
                              leak_globs=("rubric*", "expected*", "score*"))
        self.prompt, source, _ = fixture(family, args.seed+1)
        self.task_files(family).mkdir()
        (self.task_files(family)/"input.txt").write_text(source, encoding="utf-8")
        base = json.loads(CATALOG.read_bytes())[family]["workflow"]
        tree.write_tree(self.substrate.surface(), {PROMPT: base}, self.base_harness(), stubs=False)
        self.runs = {}

    def tasks(self, split="all"):
        return [self.family]

    def domain_of(self, task_id):
        return self.family

    def task_prompt(self, task_id):
        return self.prompt

    def task_files(self, task_id):
        return self.root/"source"

    def base_harness(self):
        return self.root/"base"

    def validate_tree(self, harness):
        if set(harness) != {PROMPT} or not 0 < len(harness[PROMPT].encode()) <= 4096:
            raise ValueError("Only the bounded workflow is editable")

    def launch(self, request, install):
        source = (self.task_files(request.task_ref)/"input.txt").read_text(encoding="utf-8")
        directories = []
        for rid in request.run_ids:
            path = self.root/"executions"/rid
            if rid in self.runs:
                if self.runs[rid][2] != install.fingerprint:
                    raise ValueError("Conflicting rollout identity")
                directories.append(path)
                continue
            path.mkdir(parents=True)
            catalog = install.staging_dir/"catalog.json"
            result = execute(self.args, self.url, self.prompt, source, catalog, request.timeout)
            (path/"stream.json").write_text(json.dumps(result), encoding="utf-8")
            self.runs[path.name] = (result, catalog, install.fingerprint)
            directories.append(path)
        return directories

    def execute(self, task_id, harness_dir, run_id, *, timeout=None):
        install = self.substrate.materialise(harness_dir or self.base_harness(), self.spec, {"family": self.family})
        return self.substrate.execute(task_id, install, [run_id], timeout or self.args.timeout)[0]

    def delivered(self, run_dir):
        return bool(self.deliverable_text(run_dir))

    def trajectory(self, run_dir, *, obs_trunc):
        return self.substrate.read_trajectory(run_dir/"stream.json", obs_trunc=obs_trunc, max_chars=8000)

    def deliverable_text(self, run_dir):
        result = json.loads((run_dir/"stream.json").read_bytes())
        return result["answer"] if completed(result) else ""

    def deliverable_files(self, run_dir):
        return {"answer.txt": self.deliverable_text(run_dir)}


def promote_candidate(samples, family):
    """Require three distinct development inputs, no regressions and a measured gain."""
    if len({s["seed"] for s in samples}) != len(samples) or len(samples) < 3:
        return False
    accuracy_gain = False
    savings = 0
    known_cost = True
    for sample in samples:
        base, candidate, target = sample["base"], sample["candidate"], sample["target"]
        # A semantic run is never a learning label without independent clearance.
        for result in (base, candidate):
            semantic = (result.get("metrics") or {}).get("semantic")
            if semantic is not None and semantic.get("learningEligible") is not True:
                return False
        if target is None or not completed(base) or not grade(candidate, target, family):
            return False
        accuracy_gain |= not grade(base, target, family)
        if all(type(r["tokens"]) is int and r["tokens"] > 0 for r in (base, candidate)):
            savings += base["tokens"] - candidate["tokens"]
        else:
            known_cost = False
    return accuracy_gain or (known_cost and savings > 0)


def study(args, url):
    rows = []
    for family in ([args.family] if args.family else FAMILIES):
        with tempfile.TemporaryDirectory() as tmp:
            adapter = Adapter(args, url, Path(tmp), family)
            editor = Editor(adapter.spec.channels["proposer"])
            editor.family = family
            mode = mode_token(args.mode)
            result = run_task(family, args.k, adapter=adapter, prop=editor,
                              runs_root=adapter.spec.runs_root, modes=(mode,), seed=args.seed)
            selected = result.selections.get(mode, {})
            if result.status != "ok" or not selected.get("chosen_label") or selected.get("chosen_tree_is_base"):
                rows.append(dict(family=family,k=args.k,mode=args.mode,selected=None,passed=False,
                                 status=result.status, development_runs=len(adapter.runs)))
                continue
            proposed = selected["chosen_label"]
            # A forced upstream choice is not approval. Fall back before opening
            # the evaluation fixture when no nominee matches the public development input.
            verified = getattr(editor, "source_match", False)
            nominee = adapter.runs[proposed][1]
            validation = []
            if verified:
                for seed in range(args.seed + 2, args.seed + 5):
                    question, data, _ = fixture(family, seed)
                    target = source_value(family, question, data)
                    base = execute(args, url, question, data, CATALOG)
                    candidate = execute(args, url, question, data, nominee)
                    validation.append(dict(seed=seed, base=base, candidate=candidate, target=target))
            promote = promote_candidate(validation, family)
            catalog = nominee if promote else CATALOG
            prompt, source, expected = fixture(family, args.seed)
            final = execute(args, url, prompt, source, catalog)
            _, _, reference = fixture(family, args.seed+1)
            probes = {name: dict(**run, workflow_sha256=digest, passed=grade(run, reference, family))
                      for name, (run, _, digest) in sorted(adapter.runs.items())}
            rows.append(dict(family=family, k=args.k, mode=args.mode, proposed=proposed,
                             selected=proposed if promote else "base", development=probes, validation=validation, promoted=promote,
                             development_source_match=verified,
                             workflow=json.loads(catalog.read_bytes())[family]["workflow"],
                             passed=grade(final, expected, family), **final))
    return rows
