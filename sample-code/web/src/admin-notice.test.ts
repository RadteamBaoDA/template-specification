import { afterEach, describe, expect, it, vi } from "vitest";
import { achlOffNotice, probeAchl } from "./Admin";

afterEach(() => vi.unstubAllGlobals());

describe("ACHL admin probe notice", () => {
  it("a 401 from the probe is not reported as ACHL being disabled", async () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "unauthorized" }), { status: 401 }));
    const code = await probeAchl();
    expect(code).not.toBeNull();
    expect(achlOffNotice(code!)).not.toContain("disabled");
    expect(achlOffNotice(code!)).toContain(code!);
  });

  it("achl_disabled keeps the disabled wording", async () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "achl_disabled" }), { status: 503 }));
    expect(achlOffNotice((await probeAchl())!)).toBe("ACHL is disabled: this view is read-only.");
  });

  it("a reachable ACHL gives no probe code", async () => {
    vi.stubGlobal("fetch", async () => new Response("[]", { status: 200, headers: { "content-type": "application/json" } }));
    expect(await probeAchl()).toBeNull();
  });
});
