"""[H] BenchmarkAdapter over the BE's fixtures and rollouts (duck-typed; no OpenCode, no judge)."""
import json
import re
from pathlib import Path

from harness2.core import tree as harness_tree
from harness2.core.spec import BenchPrompts, BenchSpec, ChannelSpec

from . import convert
from .substrate import RustAgentSubstrate

PROMPT_WORK = "produce the requested deliverable from the supplied source files"
LEAK_GLOBS = ("expected*", "reference*")
CHANNEL_MODEL = "be/editor"
PARENT_KINDS = {"prompt": "systemprompt.md", "tool_guidance": "tool_descriptions/tool_guidance.md"}


def slug(value):
    return value.replace("/", "__")


def _name(item_id):
    return re.split(r"@", item_id, maxsplit=1)[0]


def _parent_map(items):
    """path -> {id, sha256} for the parent items that the tree carries."""
    return {rel: {"id": item["id"], "sha256": convert.sha256_hex(item["text"])}
            for rel, item in _parent_items(items).items()}


def _parent_items(items):
    out = {}
    for item in items:
        kind = item.get("kind")
        if kind == "skill":
            out[f"skills/{_name(item['id'])}/SKILL.md"] = item
        elif kind in PARENT_KINDS:
            out[PARENT_KINDS[kind]] = item
    return out


def _parent_tree(items):
    tree = {}
    for item in items:
        kind = item.get("kind")
        if kind == "skill":
            tree[f"skills/{_name(item['id'])}/SKILL.md"] = item["text"]
        elif kind in PARENT_KINDS:
            tree[PARENT_KINDS[kind]] = item["text"]
    return tree


class AchlFixtureAdapter:
    def __init__(self, be, study, root):
        self.be = be
        self.study = study
        self.root = Path(root)
        self.substrate = RustAgentSubstrate()
        self.spent_usd = 0.0
        self.rollout_parent = None  # parent digest the baseline rollouts ran on
        # The lesson that rides in every candidate package rollout: the parent's own until an adopted candidate brings a new one,
        # so a promoted lesson is never dropped silently by the next candidate.
        parent_lesson = next((i["text"] for i in study["parentRelease"]["items"] if i.get("kind") == "lesson"), None)
        found = convert.lesson_from_item_text(parent_lesson)
        self.lesson = {k: v for k, v in found.items() if v} if found else None
        self.parent_map = _parent_map(study["parentRelease"]["items"])
        # approved alternates keep their catalog id when an arm installs them (the BE sees an approved ref, not new text)
        self.parent_map.update(_parent_map(study.get("alternateItems", [])))
        self._fixtures = None
        channel = ChannelSpec("opencode", CHANNEL_MODEL)
        self.spec = BenchSpec(
            name="achl",
            runs_root=self.root / "runs",
            install_mode="workspace_config",
            prompts=BenchPrompts(work=PROMPT_WORK),
            channels={"proposer": channel, "selector": channel},
            leak_globs=LEAK_GLOBS,
        )

    def _index(self):
        if self._fixtures is None:
            self._fixtures = {}
            for split in ("dev", "holdout"):
                for fixture in self.be.fixtures(split, self.study["family"]):
                    self._fixtures[fixture["id"]] = fixture
        return self._fixtures

    def tasks(self, split="all"):
        dev = list(self.study["devFixtureIds"])
        holdout = list(self.study["holdoutFixtureIds"])
        return {"dev": dev, "holdout": holdout}.get(split, dev + holdout)

    def domain_of(self, task_id):
        return self.study["family"]

    def task_prompt(self, task_id):
        return self._index()[task_id]["prompt"]

    def group_of(self, task_id):
        return self._index()[task_id]["group"]

    def task_files(self, task_id):
        directory = self.root / "sources" / slug(task_id)
        for rel, text in self._index()[task_id].get("inputs", {}).items():
            dest = directory / harness_tree.normalize_rel(rel)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(text, encoding="utf-8")
        return directory

    def base_harness(self):
        directory = self.root / "base"
        if not directory.is_dir():
            tree = _parent_tree(self.study["parentRelease"]["items"])
            harness_tree.write_tree(self.substrate.surface(), tree, directory, stubs=False)
        return directory

    def draft(self, tree_dir):
        return convert.tree_to_draft(tree_dir, self.parent_map)

    def execute(self, task_id, harness_dir, run_id, *, timeout=None):
        run_dir = self.root / "executions" / slug(run_id)
        if harness_dir is None:
            self.rollout_parent = self.study["parentRelease"]["digest"]
        if (run_dir / "done").is_file():
            return run_dir
        study_id = self.study["studyId"]
        if harness_dir is None:
            result = self.be.rollout(study_id, task_id, release_digest=self.rollout_parent)
        else:
            draft = self.draft(harness_dir)
            package = {"items": draft["items"], "manifest": draft["manifest"]}
            if self.lesson:
                package["lesson"] = self.lesson
            result = self.be.rollout(study_id, task_id, package_draft=package)
        self.spent_usd += float(result.get("chargeUsd") or 0.0)
        run_dir.mkdir(parents=True, exist_ok=True)
        for rel, text in (result.get("deliverables") or {}).items():
            dest = run_dir / "deliverables" / harness_tree.normalize_rel(rel)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(text, encoding="utf-8")
        (run_dir / "trajectory.md").write_text(result.get("trajectory") or "", encoding="utf-8")
        (run_dir / "digest.txt").write_text(result.get("packageDigest") or "", encoding="utf-8")
        code = result.get("code") or ""
        passed = code == "OK"
        outcome = {"status": "ok" if passed else "failed", "failedChecks": [] if passed else [code]}
        (run_dir / "outcome.json").write_text(json.dumps(outcome), encoding="utf-8")
        (run_dir / "done").write_text("", encoding="utf-8")
        return run_dir

    def package_digest(self, run_dir):
        """Digest of the package the BE ran for this execution ("" when unknown)."""
        path = Path(run_dir) / "digest.txt"
        return path.read_text(encoding="utf-8") if path.is_file() else ""

    def outcome(self, run_dir):
        path = Path(run_dir) / "outcome.json"
        return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else None

    def _deliverables(self, run_dir):
        base = Path(run_dir) / "deliverables"
        if not base.is_dir():
            return {}
        return {p.relative_to(base).as_posix(): p.read_text(encoding="utf-8")
                for p in sorted(base.rglob("*")) if p.is_file()}

    def delivered(self, run_dir):
        return bool(self._deliverables(run_dir))

    def trajectory(self, run_dir, *, obs_trunc):
        return (Path(run_dir) / "trajectory.md").read_text(encoding="utf-8")[:obs_trunc]

    def deliverable_files(self, run_dir):
        return self._deliverables(run_dir)

    def deliverable_text(self, run_dir):
        return "".join(f"## {name}\n{text}\n\n" for name, text in self._deliverables(run_dir).items())

    def validate_tree(self, tree):
        """Paths, then the BE package shape: exactly one prompt and exactly one skill (else 422 invalid_draft)."""
        self.validate_paths(tree)
        skills = [rel for rel in tree if re.fullmatch(r"skills/[^/]+/SKILL\.md", harness_tree.normalize_rel(rel))]
        if "systemprompt.md" not in tree or len(skills) != 1:
            raise ValueError("a package has exactly one systemprompt.md and exactly one skill: "
                             "edit or replace the existing skill, never add a second")

    def validate_paths(self, tree):
        problems = []
        for rel, text in tree.items():
            try:
                normal = harness_tree.normalize_rel(rel)
            except ValueError as exc:
                problems.append(str(exc))
                continue
            if convert.kind_of(normal, text if isinstance(text, str) else "") in ("code", "unknown"):
                problems.append(
                    f"{rel}: not packaged (R3, rejected); allowed are systemprompt.md, "
                    "tool_descriptions/tool_guidance.md and skills/<name>/SKILL.md"
                )
        if problems:
            raise ValueError("; ".join(problems))

    def score(self, run_dir, task_id):
        outcome = self.outcome(run_dir)
        if not outcome or outcome.get("status") not in ("ok", "failed"):
            return None
        return {"n_passed": 1 if outcome["status"] == "ok" else 0, "n_criteria": 1}
