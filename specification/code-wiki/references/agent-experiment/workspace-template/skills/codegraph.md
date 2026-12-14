# Skill: using the code graph (gitnexus MCP)

Always pass `repo: "RadteamBaoDA_Umwelt-OS"`.

| Need | Tool |
|---|---|
| Find code for a concept or flow | `query` with a short natural-language `search_query` |
| Callers, callees, imports of one symbol | `context` with `name` (add `file_path` when ambiguous) |
| Everything that depends on a symbol (for exclusivity claims) | `impact` with `direction: "upstream"` |
| HTTP routes and their handlers | `route_map` |
| Path between two symbols | `trace` |
| Precise structural questions | `cypher` |

Rules:
- The graph points you to code; it is not a citation. Read the file lines before you cite them.
- A missing edge does not prove absence. Confirm "nobody else uses X" with grep over `../repo` as well.
- Graph results include `filePath` and line spans: use them to open the right range.
