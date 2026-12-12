# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repo is

A **specification workspace**, not an application. Output is SRS documents (requirements + design) for new features of an in-house RAG AI application. There is nothing to build, lint or test here. Specs are later handed to a separate repo, where they are traced against source code and checked for feasibility with Speckit — so every requirement must be concrete enough for an implementation agent to act on without re-investigating.

The target RAG application is modelled on RAGFlow's system design: **FE → BE → worker → sync**, backed by **PostgreSQL, OpenSearch, Redis, S3-compatible storage**. RAG chat and search (RAGFlow-like) are already built; current work specs additional features using the open-source projects cloned here as references.

## Layout

- `specification/<feature>/` — the only tracked content. One folder per feature:
  - `YYYY-MM-DD-<feature>-design.en.md` — normative SRS.
  - `YYYY-MM-DD-<feature>-design.vi.md` — Vietnamese translation, same structure/line layout; EN wins on conflict.
  - optional companions (e.g. `*-skill-packs.en/vi.md`) and implementation plans (`*-plan.md`, superpowers `writing-plans` format).
  - `references/ui-design/` — static HTML mockups. Open `index.html` directly in a browser; no build. `dc-lite.js` is a tiny standalone renderer for exported canvas mockups.
- Reference clones at repo root, **gitignored, read-only, for understanding only** (never edit them as part of spec work, never copy code blindly):
  `ragflow/`, `WeKnora/`, `deepwiki-open/`, `anything-llm/`, `litellm/`, `OmniRoute/`, `deepseek-harness/`. Several have their own `CLAUDE.md`/`AGENTS.md` — those govern work inside those repos only.
- `.remember/`, `.superpowers/` — session tooling state, not specs.

Current specs: `mcp/` (SPEC-MCPGW-001), `token-dashboard/` (SPEC-TOKDASH-001), `source-code-understanding/` (SPEC-AGSBX-001, agentic sandbox), `docs-wiki/` (SPEC-DWIKI-001, WeKnora fork), `code-wiki/` (SPEC-CWIKI-001 + companion -SP, deepwiki-open as reference). Specs cross-reference each other by Document ID (e.g. MCPGW §6.3 hosts the sandbox endpoint from AGSBX).

## Spec conventions (follow existing docs exactly)

- Header table: Document ID (`SPEC-<NAME>-001`), Version, Date, Audience, Language, Status, Change note. Bump version and add a change-note entry on every substantive edit.
- §0 Conventions: RFC 2119 keywords; requirement IDs `FR-<AREA>-nn`, `NFR-nn`, `UI-nn`, `AC-nn` (acceptance tests, Given/When/Then), decisions `D-n`, open points `Q-n`, anti-requirements `AR-n`. Never renumber existing IDs; append new ones.
- Standard closing sections: reuse map (REUSE / CHANGE / NEW vs the reference project), delivery plan + acceptance tests, risks, decisions and open points, "Left to the builder", reference map.
- Reference claims cite the pinned upstream commit, e.g. `[ref: path]` at WeKnora tag v0.9.1 `3e7749a`, deepwiki-open `327da97`. Local clones may sit at a different HEAD — check with `git -C <repo> show <commit>:<path>` when precision matters. Anything not confirmed by reading source is marked **(unverified)** or listed as an open point.
- Author's own calls are marked **(author's call)** so the owner can overrule them.

## Workflow

1. Draft/edit the **EN** file first and get owner approval.
2. Then sync the **VI** file: translate prose, keep headings/IDs/tables aligned, keep code blocks, YAML, identifiers and technical terms byte-identical to EN.
3. Commit only after approval. Message style: `docs(spec): <summary>` / `docs(plan): <summary>`. Commit EN + VI together; leave unrelated changes (e.g. `.gitignore`) out unless asked.

The user communicates in Vietnamese; specs are written in English (normative) plus the VI translation.
