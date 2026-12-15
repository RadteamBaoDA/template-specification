---
name: wiki-codegraph
description: How to use the code-graph MCP tools when writing a Code Wiki page - which tool answers which question, and why a missing edge proves nothing.
---

# Skill: using the code graph
| Need | Tool capability (names per the mounted server) |
|---|---|
| Find code for a concept or flow | search / query |
| Callers, callees, imports of one symbol | symbol context |
| Everything that depends on a symbol (exclusivity claims) | upstream impact |
| HTTP routes and their handlers | route map |
| Path between two symbols | trace |
Rules:
- The graph points you to code; it is not a citation. Read the lines before you cite them.
- A missing edge does not prove absence. Confirm "nobody else uses X" with a text search over the source root as well.
- To prove a count, list the items from the source (not only from the graph) and count them.
