"""The Rust agent substrate: surface declaration and draft materialisation. Rollouts run in the BE."""
from pathlib import Path

from harness2.core import tree as harness_tree
from harness2.core.tree import SurfaceSpec

from . import convert, prompt_surface  # noqa: F401  (registers the 'rust' prompt surface)


class RustAgentSubstrate:
    name = "rust"

    def surface(self):
        return SurfaceSpec(
            name="rust",
            always_on=("systemprompt.md", "tool_descriptions/tool_guidance.md"),
            always_on_max=24000,
            always_on_cap_reason="the Rust agent loads these files into every prompt",
            skill_dir="skills",
            skill_name_rule="must_match",
            trigger_hint="name the skill {name} in systemprompt.md",
            # Rust's always-on text is systemprompt.md, so autotrigger writes skill trigger lines
            # there. None would make harness2 write a `None` key, materialised as a file named None.
            autotrigger_file="systemprompt.md",
            trigger_line="- Skill `{name}`: {desc}.",
            subagent_requires_mode=False,
            plugin_dir=None,
            hooks_file=None,
            reject_empty_always_on=False,
        )

    def materialise(self, tree, dest):
        """Write the tree under dest and return its package draft (items, manifest, diff)."""
        path = harness_tree.write_tree(self.surface(), tree, dest, stubs=False)
        return convert.tree_to_draft(path)

    def execute(self, task_ref, install, run_ids, timeout):
        raise NotImplementedError("rollouts are driven by AchlFixtureAdapter.execute")

    def read_trajectory(self, stream_path, *, obs_trunc, max_chars, args_trunc=400):
        text = Path(stream_path).read_text(encoding="utf-8")
        return text[: min(obs_trunc, max_chars)]

    def preflight(self):
        return None
