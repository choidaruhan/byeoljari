// Routing evaluation helpers.
import { search } from "./search.mjs";

export function runEval(cases, { limit = 5, root } = {}) {
  let p1 = 0;
  let r3 = 0;
  let r5 = 0;
  const rows = [];
  for (const c of cases) {
    const ids = search(c.query, { limit, root }).results.map((r) => r.id);
    const isP1 = c.expect.includes(ids[0]);
    const isR3 = ids.slice(0, 3).some((id) => c.expect.includes(id));
    const isR5 = ids.some((id) => c.expect.includes(id));
    if (isP1) p1++;
    if (isR3) r3++;
    if (isR5) r5++;
    rows.push({ query: c.query, got: ids, expect: c.expect, p1: isP1, r3: isR3, r5: isR5 });
  }
  return { total: cases.length, p1, r3, r5, rows };
}
