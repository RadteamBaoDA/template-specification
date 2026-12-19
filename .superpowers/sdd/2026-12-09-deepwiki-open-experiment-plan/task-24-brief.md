### Task 24: Frontend — pass `wiki_type` and `engine` from the page URL

`difficulty: normal` — two small edits and one helper.
Checks covered: GA/FA App. A "existing frontend renders the pages unchanged"; selection of the new variants (PC-27).

**Files:**
- Modify: `src/utils/wikiTask.ts`, `src/app/[owner]/[repo]/page.tsx`
- Test: `tests/frontend/wikiVariant.test.mjs`

**Interfaces:**
- Consumes: `WikiTaskSubmitRequest`, `submitWikiTask` (existing), `useSearchParams()` (`searchParams` at line ~105 of `page.tsx`).
- Produces (`wikiTask.ts`):
  - `TaskStatusValue` gains `| 'understanding'`.
  - `WikiTaskSubmitRequest` gains `wiki_type?: 'comprehensive' | 'concise' | 'functional';` and `engine?: 'v1' | 'v2';`.
  - `export function wikiVariantFromParams(params: { get(name: string): string | null }): { wiki_type?: 'comprehensive' | 'concise' | 'functional'; engine?: 'v1' | 'v2' }` — returns only recognised values; anything else is left out.
- `page.tsx`: `const wikiVariant = useMemo(() => wikiVariantFromParams(searchParams), [searchParams]);` next to the existing `searchParams`; `...wikiVariant,` added at the end of the object passed to `submitWikiTask({...})` (around line 484); if that code sits in a `useCallback`/`useEffect` with a dependency array, add `wikiVariant` to it; `messageForStatus` gets `case 'understanding': return 'Understanding repository...';` before `default`. Nothing else changes (the existing `comprehensive` flag, cache keys and modals stay as they are).

- [ ] **Step 1: Write the failing test**

```js
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { wikiVariantFromParams } from '../../src/utils/wikiTask.ts';

const p = (q) => new URLSearchParams(q);

test('reads known values', () => {
  assert.deepEqual(wikiVariantFromParams(p('wiki_type=functional&engine=v2')), { wiki_type: 'functional', engine: 'v2' });
});
test('drops unknown values', () => {
  assert.deepEqual(wikiVariantFromParams(p('wiki_type=other&engine=v9')), {});
  assert.deepEqual(wikiVariantFromParams(p('')), {});
});
```

- [ ] **Step 2: Run it** — `node --test tests/frontend/wikiVariant.test.mjs`. Expected: FAIL (export missing).
- [ ] **Step 3: Implement** the helper and the two `page.tsx` edits.
- [ ] **Step 4: Run** `node --test "tests/frontend/*.test.mjs"`. Expected: PASS. (`node_modules` is absent in this clone, so `npm run lint`/`tsc` cannot run; if `node_modules` exists, also run `npx tsc --noEmit -p .` and report its result.)
- [ ] **Step 5: Run the full new suite** (backend) and the regression command.

---

