import { describe, expect, it, vi } from "vitest";
import { UNAUTHORIZED_EVENT, downloadFile } from "./api";
import { isReadOnly } from "./Admin";
import { applyEvent, initialState, type AchlResult, type UiEvent } from "./events";
import { DISCLAIMER, SCAN_TEXT, STATUS_TEXT, downloadState, limitationText, resultText } from "./VerifiedRun";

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
        conversationId: "conv-1",
        files: [{ id: "f1", name: "report.md", scanStatus: "clean" }],
        limitations: ["NOT_CHECKED:prof.totals", "names_not_checked"],
      },
    };
    const state = applyEvent(initialState, result);
    expect(state.achlResult?.status).toBe("verified");
    expect(state.achlResult?.conversationId).toBe("conv-1"); // the run's own id, so history and remounts can download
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
    conversationId: "conv-1",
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

  it("keeps every fixed status and scan phrase free of correctness claims", () => {
    for (const text of [...Object.values(STATUS_TEXT), ...Object.values(SCAN_TEXT)]) expect(text).not.toMatch(/correct|legally/i);
  });

  it("includes the per-file scan text", () => {
    expect(resultText({ ...base, files: [{ id: "f1", name: "report.md", scanStatus: "secret_blocked" }] })).toContain(SCAN_TEXT.secret_blocked);
  });

  it("maps an unknown checker limitation to a fixed phrase", () => {
    expect(limitationText("the output is legally correct")).toBe("Other limitation reported by the checker");
    expect(limitationText("NOT_CHECKED:prof.totals")).toBe("Not checked: prof.totals");
    expect(limitationText("names_not_checked")).toBe("Names not checked");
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

  // M-8: an admin may release a blocked output. The card cannot know, so the button stays live and the backend decides (403 scan_blocked).
  it("attempts the download for secret_blocked and scan_failed so a released output is reachable", () => {
    expect(downloadState("secret_blocked")).toBe("download");
    expect(downloadState("scan_failed")).toBe("download");
  });

  it("asks for confirmation on pii_warn", () => {
    expect(downloadState("pii_warn")).toBe("confirm");
  });

  it("is enabled when the scan is clean", () => {
    expect(downloadState("clean")).toBe("download");
  });
});

describe("download 401", () => {
  it("dispatches the unauthorized event so the shell shows the login screen", async () => {
    const dispatch = vi.fn();
    vi.stubGlobal("window", { dispatchEvent: dispatch });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ error: "unauthorized" }), { status: 401 })));
    await expect(downloadFile("f1", "conv-1", false)).rejects.toThrow();
    expect(dispatch).toHaveBeenCalledOnce();
    expect((dispatch.mock.calls[0]![0] as Event).type).toBe(UNAUTHORIZED_EVENT);
    vi.unstubAllGlobals();
  });
});

describe("admin read-only state", () => {
  it("is read-only until the probe says ACHL is on", () => {
    expect(isReadOnly(null)).toBe(true); // probe pending
    expect(isReadOnly(false)).toBe(true); // ACHL disabled
    expect(isReadOnly(true)).toBe(false);
  });
});
