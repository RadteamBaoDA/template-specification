import { describe, expect, it } from "vitest";
import { applyEvent, initialState, type AchlResult, type UiEvent } from "./events";
import { DISCLAIMER, downloadState, resultText } from "./VerifiedRun";

const stage = (seq: number, name: string): UiEvent => ({ seq, type: "achl.stage", data: { stage: name } });

describe("verified-run events", () => {
  it("folds achl.stage events in arrival order", () => {
    const names = ["provisioning", "agent", "checks", "repair", "recheck", "done"];
    const state = names.map((n, i) => stage(i + 1, n)).reduce(applyEvent, initialState);
    expect(state.achlStages).toEqual(names);
  });

  it("stores the result card data from achl.result", () => {
    const result: UiEvent = {
      seq: 1,
      type: "achl.result",
      data: {
        status: "verified",
        checks: [{ checkId: "prof.artifacts", verdict: "pass" }],
        releaseId: "rel-1",
        files: [{ id: "f1", name: "report.md", scanStatus: "clean" }],
        limitations: ["NOT_CHECKED:prof.totals", "names_not_checked"],
      },
    };
    const state = applyEvent(initialState, result);
    expect(state.achlResult?.status).toBe("verified");
    expect(state.achlResult?.files).toEqual([{ id: "f1", name: "report.md", scanStatus: "clean" }]);
    expect(state.achlResult?.limitations).toEqual(["NOT_CHECKED:prof.totals", "names_not_checked"]);
  });
});

describe("verified-run card text", () => {
  const base: AchlResult = {
    status: "verified",
    checks: [
      { checkId: "prof.artifacts", verdict: "pass" },
      { checkId: "prof.totals", verdict: "fail" },
    ],
    releaseId: "rel-1",
    files: [{ id: "f1", name: "report.md", scanStatus: "clean" }],
    limitations: ["NOT_CHECKED:legal.pinpoint", "names_not_checked"],
  };

  // Test choice: the fixed disclaimer contains "correct" and "legal" by design, so the rule applies to the dynamic text only.
  it("never claims business or legal correctness in its dynamic text", () => {
    for (const status of ["verified", "incomplete", "failed", "cancelled"]) {
      for (const scan of ["clean", "pii_warn", "secret_blocked", "scan_failed", "pending"]) {
        const text = resultText({ ...base, status, files: [{ id: "f1", name: "report.md", scanStatus: scan }] });
        expect(text).not.toMatch(/correct|legally/i);
      }
    }
  });

  it("keeps the fixed structure-only disclaimer", () => {
    expect(DISCLAIMER).toBe("Checks prove structure, not business or legal correctness");
  });

  it("lists unchecked items as not checked", () => {
    const text = resultText(base);
    expect(text).toContain("Not checked: legal.pinpoint");
    expect(text).toContain("Names not checked");
  });
});

describe("download state", () => {
  it("is disabled while the scan is pending", () => {
    expect(downloadState("pending")).toBe("disabled");
  });

  it("is disabled for secret_blocked and scan_failed", () => {
    expect(downloadState("secret_blocked")).toBe("disabled");
    expect(downloadState("scan_failed")).toBe("disabled");
  });

  it("asks for confirmation on pii_warn", () => {
    expect(downloadState("pii_warn")).toBe("confirm");
  });

  it("is enabled when the scan is clean", () => {
    expect(downloadState("clean")).toBe("download");
  });
});
