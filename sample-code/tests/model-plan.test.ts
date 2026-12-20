import { describe, expect, it } from "vitest";
import { parseEnvModels } from "../app/env-models.js";
import { buildPairs, DEFAULT_PLAN, pairEvidence, parsePlanArg, planFor, playwrightStatuses, casePrompt, type PairSession } from "../scripts/model-plan.js";
import { readFileSync } from "node:fs";

const env = {
  AGENT_MODELS: "fr,loc",
  AGENT_MODEL_FR_KIND: "frontier",
  AGENT_MODEL_FR_BASE_URL: "https://api.frontier.example/v1",
  AGENT_MODEL_FR_MODEL: "m",
  AGENT_MODEL_FR_API_KEY: "sk-secret",
  AGENT_MODEL_FR_PRICE_IN_USD_PER_MTOK: "1",
  AGENT_MODEL_FR_PRICE_OUT_USD_PER_MTOK: "2",
  AGENT_MODEL_LOC_KIND: "local",
  AGENT_MODEL_LOC_BASE_URL: "http://127.0.0.1:8000/v1",
  AGENT_MODEL_LOC_MODEL: "m",
};
const models = parseEnvModels(env).models;

describe("model plan", () => {
  it("shipped default file equals DEFAULT_PLAN", () => {
    expect(JSON.parse(readFileSync("e2e/model-plan.json", "utf8"))).toEqual(DEFAULT_PLAN);
  });
  it("expands selectors in plan then AGENT_MODELS order", () => {
    const pairs = buildPairs({ smoke: ["*"], legal: ["frontier:*"], office: ["loc"], web: ["local:*", "fr"] }, models);
    expect(pairs.map((p) => `${p.case}@${p.model}`)).toEqual(["smoke@fr", "smoke@loc", "legal@fr", "office@loc", "web@fr", "web@loc"]);
  });
  it("names the case and selector on bad plans, never a url or key", () => {
    expect(() => buildPairs({ nope: ["*"] }, models)).toThrow(/unknown case nope/);
    expect(() => buildPairs({ legal: ["ghost"] }, models)).toThrow(/case legal.*ghost/);
    expect(() => buildPairs({ legal: [] }, models)).toThrow(/case legal/);
    const onlyLocal = [models[1]!];
    expect(() => buildPairs({ code: ["frontier:*"] }, onlyLocal)).toThrow(/case code.*match no preset model/);
    for (const f of [() => buildPairs({ legal: ["ghost"] }, models), () => buildPairs({ code: ["frontier:*"] }, onlyLocal)]) {
      try { f(); } catch (e) { expect((e as Error).message).not.toMatch(/sk-secret|https?:/); }
    }
  });
  it("--model filters, --all-models is the default plan, both exclusive with a file", () => {
    const base = { model: null, allModels: false, planPath: null };
    expect(planFor(models, { ...base, model: "loc" }).every((p) => p.model === "loc")).toBe(true);
    expect(planFor(models, { ...base, allModels: true })).toHaveLength(12);
    expect(planFor(models, base)).toHaveLength(12);
    expect(() => planFor(models, { ...base, allModels: true, planPath: "x.json" })).toThrow(/mutually exclusive/);
    expect(() => planFor(models, { ...base, planPath: "e2e/missing.json" })).toThrow(/missing/);
  });
  it("parsePlanArg", () => {
    expect(parsePlanArg(["--live-sandbox"])).toBeNull();
    expect(parsePlanArg(["--plan"])).toBe("e2e/model-plan.json");
    expect(parsePlanArg(["--plan", "--live-sandbox"])).toBe("e2e/model-plan.json");
    expect(parsePlanArg(["--plan", "p.json"])).toBe("p.json");
    expect(parsePlanArg(["--plan=q.json"])).toBe("q.json");
  });
  it("maps pairs to sessions by providerId + prompt", () => {
    const ok = (id: string, providerId: string, prompt: string, over: Partial<PairSession> = {}): PairSession => ({ id, providerId, prompt, status: "completed", outcome: "completed", cleanup: "done", remainingSandboxes: [], ...over });
    const sessions = [ok("s1", "pa", casePrompt("smoke")), ok("s2", "pb", casePrompt("smoke"), { cleanup: "pending" }), ok("s3", "pa", casePrompt("legal"))];
    const used = (id: string) => (id === "s3" ? 0 : 5);
    expect(pairEvidence({ case: "smoke", model: "a" }, "pa", sessions, used)).toBeNull();
    expect(pairEvidence({ case: "smoke", model: "b" }, "pb", sessions, used)).toMatch(/cleanup/);
    expect(pairEvidence({ case: "legal", model: "a" }, "pa", sessions, used)).toMatch(/proxy/);
    expect(pairEvidence({ case: "code", model: "a" }, "pa", sessions, used)).toMatch(/no session/);
  });
  it("reads Playwright titles", () => {
    const m = playwrightStatuses({ suites: [{ specs: [], suites: [{ specs: [{ title: "legal @ fr", ok: true }, { title: "web @ fr", ok: false }] }] }] });
    expect(m.get("legal @ fr")).toBe(true);
    expect(m.get("web @ fr")).toBe(false);
  });
});

describe("MAX_MODELS", () => {
  const names = (n: number) => Array.from({ length: n }, (_, i) => `m${i}`);
  const cfg = (n: number) => ({ AGENT_MODELS: names(n).join(","), ...Object.fromEntries(names(n).flatMap((x) => [[`AGENT_MODEL_${x.toUpperCase()}_KIND`, "local"], [`AGENT_MODEL_${x.toUpperCase()}_BASE_URL`, "http://127.0.0.1:1/v1"], [`AGENT_MODEL_${x.toUpperCase()}_MODEL`, "m"]])) });
  it("accepts 32, refuses 33", () => {
    expect(parseEnvModels(cfg(32)).models).toHaveLength(32);
    expect(() => parseEnvModels(cfg(33))).toThrow(/more than 32/);
  });
});
