---
name: wiki-coverage
description: Coverage rules for a Code Wiki page - read every file of the scope, cover every must-cover item, final gap check.
---

# Skill: coverage
A new developer must be able to find every public part of the scope in this wiki.
1. List every source file of each page's scope. Read every non-test file before writing its page. Never describe a file you have not read.
2. Cover every item in the page's "Must cover" list, with a citation to its range.
3. Server component pages also cover: every HTTP route; every agent or tool registration; the public API functions; schema and model classes with key fields and limits; guards and dependencies used by its routes; seeding and erasure hooks; background jobs.
4. Web component pages also cover: every exported screen or component, what it renders, which API or query hooks it calls, and the routes it serves.
5. Before finishing, compare file lists and must-cover lists with the pages. Any file or item no page cites is a gap: read it and add it, or state in one cited sentence what it contains.
