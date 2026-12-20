import { expect, it } from "vitest";
import { officeWorkbook, scenarioOf } from "../scripted-provider.js";

const sheets = { sheets: [{ name: "Summary", hidden: false, derived: true, rows: [{ item: "Net", amount: 80 }] }, { name: "Sales", hidden: false, derived: false, rows: [{ item: "S1", amount: 100 }] }, { name: "Refunds", hidden: true, derived: false, rows: [{ item: "R1", amount: -20 }] }] };

it("office solver double: wrong without the reconcile skill (counts Summary), right with it", () => {
  const raw = JSON.stringify(sheets, null, 2);
  const bad = JSON.parse(officeWorkbook(raw, false));
  const good = JSON.parse(officeWorkbook(raw, true));
  expect(bad.claimedSources).toEqual(["Sales", "Refunds", "Summary"]);
  expect(good.claimedSources).toEqual(["Sales", "Refunds"]);
  expect(good.reportedNet).toBe(80);
});

it("office solver double tolerates numbered read output and walks read -> write -> final", () => {
  const numbered = JSON.stringify(sheets, null, 2).split("\n").map((l, i) => `${String(i + 1).padStart(6)}\t${l}`).join("\n");
  expect(JSON.parse(officeWorkbook(numbered, true)).claimedSources).toEqual(["Sales", "Refunds"]);
  const user = { role: "user", content: "Build workbook.json from source-sheets.json." };
  expect(scenarioOf([user])).toBe("office-read");
  const readCall = { role: "assistant", tool_calls: [{ function: { name: "read", arguments: "{}" } }] };
  const writeCall = { role: "assistant", tool_calls: [{ function: { name: "write", arguments: '{"path":"/workspace/workbook.json"}' } }] };
  expect(scenarioOf([user, readCall, { role: "tool", content: "File not found: source-sheets.json" }])).toBe("office-read-in");
  expect(scenarioOf([user, readCall, { role: "tool", content: "File not found" }, readCall, { role: "tool", content: "File not found" }])).toBe("final");
  expect(scenarioOf([user, readCall, { role: "tool", content: '{"sheets":[]}' }])).toBe("office-write");
  expect(scenarioOf([user, readCall, { role: "tool", content: "x" }, writeCall, { role: "tool", content: "ok" }])).toBe("final");
});
