---
name: wiki-grounded-writing
description: Mandatory rules for writing a Code Wiki page - citation format, truth rules, style and the verification pass. Use for every wiki page you write or repair.
---

# Skill: grounded developer wiki writing
Readers are developers new to the code. A wrong sentence costs more than a missing one.

## Citations (mandatory)
- Every paragraph, list item and table row that states a fact about the code ends with a `Sources:` line on the next line.
- Format: `[modules/goals/public.py:637-726](codewiki://<repo>/modules/goals/public.py#L637-L726)`; separate several with `; `.
- Cite only lines you have read with the read tool in this session. The range must contain the code that proves the statement, and every identifier in backticks in that statement must appear in the cited lines.
- Keep ranges tight: the function or block, not the whole file.

## Truth rules
1. State only what the code shows. No guesses about intent, roadmap, performance or security strength.
2. Get the subject right: say which function, file or module does a thing. If A only opens a dialog and B performs the action, say exactly that.
3. Exclusivity words ("only", "private to", "never", "all", "every", "no other") require proof across the whole snapshot: find every user of the symbol (code graph and text search). If not proven, drop the word.
4. Identifiers, routes, constants, defaults and UI strings are copied exactly from source (case, quotes, prefix). Route paths include the router prefix.
5. Counts and inventories ("six codes", "13 handlers", "these files import X") must match an enumeration you did in this session, including fallback and default branches. If you did not enumerate, do not give a number.
6. Do not describe things outside the scope as if you had checked them.

## Style
- No meta text: never mention this task, the context, excerpts, "this page", what is not shown, or what you could not find.
- No filler intros. Start with the fact. Plain English, short sentences, present tense. Backticks for code names.
- Do not repeat a fact on several pages; link to the page that owns it.

## Verification pass (before finishing)
For every page:
1. Re-open each cited range and confirm it proves its statement. Fix the range or delete the statement.
2. Search the page for "only", "private", "never", "all", "every", "always" and recheck each against rule 3.
3. Recheck every number and list against rule 5.
4. Check every route, constant and default against source once more.
5. Remove meta sentences and empty sections. A section with nothing verified gets one cited sentence saying what the code contains.
