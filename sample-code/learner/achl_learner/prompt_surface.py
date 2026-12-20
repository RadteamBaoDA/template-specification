"""Register the Rust agent's prompt surface with Harness²'s prompt builder.

Harness² keys its prompt fragments by surface name and knows only `opencode` and `codex`.
This adds a `rust` entry as data at import time; no Harness² source is edited.
"""
from harness2.core import prompts

RUST_SURFACE_MD = """\
# THE SURFACE: the Rust lightweight agent

The editable harness has three parts. `systemprompt.md` is always on. `tool_descriptions/
tool_guidance.md` is always on and holds `active:` and `deferred:` tool lists that narrow the
tools, never widen them. `skills/<name>/SKILL.md` is on demand: a skill exists only once its name
appears in `systemprompt.md` as a trigger line, so write that line in the same edit. There are no
scripts, plugins, hooks or sub-agents; anything executable is rejected. A package has exactly one
skill: edit or replace it, never add a second."""

_INV = """\
# YOUR DIMENSION: INV -- how the agent WORKS

You own procedure, tool use and completion, not subject matter. Trace the workflow, fix its
earliest observed divergence, and match each failure to the cheapest effective component: a
concise always-on instruction, a trigger-named skill for a multi-step procedure, or a narrower
tool list. Do not add code, and do not add rules for a one-off mistake.

Define enough evidence, reserve room for every artifact, and reopen or check the {deliverable};
a successful write call does not establish usability.

{levers}

Do not add professional rules or matter facts. A parallel candidate owns them."""

_DOM = """\
# YOUR DIMENSION: DOM -- what a PRACTITIONER knows

You own the practitioner model the agent lacks: the {deliverable}, its audience and decision,
the controlling sources, the required structure and the expert omissions. Turn it into checkable
rules. A skill is the default home for domain knowledge with a recognisable trigger; always-on
text is for short facts that apply to every {domain} task. Never invent an authority or citation,
and never store this matter's facts as durable memory.

{levers}

Do not diagnose commands, retries, reading order or output paths. A parallel candidate owns
procedure; stay on practitioner knowledge."""

prompts._SURFACE_TEXTS["rust"] = prompts._SurfaceText(
    surface_md=RUST_SURFACE_MD, inv=_INV, dom=_DOM, tts_surface=RUST_SURFACE_MD)
