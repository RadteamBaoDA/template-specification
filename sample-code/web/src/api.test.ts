import { describe, expect, it } from "vitest";
import { cleanupHint, shouldAdopt, slotBusyMessage, type SessionSummary } from "./api";

const s = (over: Partial<SessionSummary>): SessionSummary => ({ id: "a", prompt: "p", status: "failed", ...over });

describe("cleanup operator hints", () => {
  it("maps each sanitized reason to an actionable hint", () => {
    expect(cleanupHint("opensandbox_unreachable")).toBe("OpenSandbox unreachable; retrying cleanup");
    expect(cleanupHint("destroy_unconfirmed")).toBe("Sandbox deletion not yet confirmed; retrying");
    expect(cleanupHint("ambiguous_create_wait")).toBe("Sandbox creation outcome unknown; slot held until sandbox deletion or operator verification");
    expect(cleanupHint(null)).toBeNull();
    expect(cleanupHint(undefined)).toBeNull();
    expect(cleanupHint("something_new")).toBeNull();
  });

  it("explains a 409 slot_busy with the pending reason when the newest run has one", () => {
    expect(slotBusyMessage([s({ cleanup: "pending", cleanupReason: "opensandbox_unreachable" })])).toBe(
      "Previous run's sandbox cleanup is pending: OpenSandbox unreachable; retrying cleanup",
    );
    expect(slotBusyMessage([s({ status: "running", cleanup: undefined })])).toBe("A run is already active. Wait for it to finish.");
    expect(slotBusyMessage([])).toBe("A run is already active. Wait for it to finish.");
  });

  it("adopts the newest run on load when it is active or its cleanup is pending", () => {
    expect(shouldAdopt(s({ status: "running" }))).toBe(true);
    expect(shouldAdopt(s({ status: "failed", cleanup: "pending" }))).toBe(true);
    expect(shouldAdopt(s({ status: "completed", cleanup: "done" }))).toBe(false);
    expect(shouldAdopt(undefined)).toBe(false);
  });
});
