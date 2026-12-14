# Skill: grounded developer wiki writing

Readers are developers new to the code. A wrong sentence costs more than a missing one.

## Citations (mandatory)

- Every paragraph, list item and table row that states a fact about the code ends with a `Sources:` line on the next line.
- Citation format, exactly (repo-relative path, inclusive 1-based lines):
  `[modules/goals/public.py:637-726](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L637-L726)`
  Separate several citations with `; `.
- Cite only lines you have read with the read tool in this session. The cited range must contain the code that proves the statement, and every identifier you put in backticks in that statement must appear in the cited lines.
- Keep ranges tight (the function or block, not the whole file).

## Truth rules

1. State only what the code shows. No guesses about intent, roadmap, performance or security strength.
2. Get the subject right: say which function, file or module does a thing. If A only opens a dialog and B performs the action, say exactly that.
3. Exclusivity words ("only", "private to", "never", "all", "every", "no other") require proof across the whole repository: search for every user of the symbol (code graph plus grep over `../repo`). If you did not prove it, drop the word.
4. Identifiers, routes, constants, defaults and UI strings must be copied exactly from source (case, quotes, prefix). Route paths include the router prefix.
5. Counting claims ("three endpoints") must match an enumeration you did.
6. Do not describe things outside the scope as if you had checked them.

## Style

- No meta text: never mention this run, the context, the excerpts, "this page", what is "not shown" or what you could not find.
- No filler intros like "This section describes". Start with the fact.
- Plain English, short sentences, present tense. Use backticks for code names.
- Do not repeat the same fact on several pages; link to the page that owns it: `[Architecture](architecture)`.

## Verification pass (before finishing)

For every page:
1. Re-open each cited range and confirm it proves its statement. Fix the range or delete the statement.
2. Search the page for "only", "private", "never", "all", "every", "always" and recheck each against rule 3.
3. Check every route, constant and default against source once more.
4. Remove meta sentences and empty sections. A section with nothing verified gets one sentence saying what the code contains, with citation.
