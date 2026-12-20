export const FAMILIES = [
  "jobbench_professional",
  "lab_legal",
  "workbuddy_office",
  "workbuddy_web",
  "workbuddy_code",
] as const;
export type Family = (typeof FAMILIES)[number];

export const LANGUAGES = ["en", "vi", "ja"] as const;
export type Language = (typeof LANGUAGES)[number];

// Fixed check → error code mapping; order is part of the contract.
export const CHECK_CODES: ReadonlyArray<{ checkId: string; code: string; order: number }> = [
  { checkId: "prof.artifacts", code: "PROF_MISSING_OUTPUT", order: 0 },
  { checkId: "prof.totals", code: "PROF_TOTAL_MISMATCH", order: 1 },
  { checkId: "legal.pinpoint", code: "LEGAL_SOURCE", order: 2 },
  { checkId: "office.safety", code: "OFFICE_HOSTILE", order: 3 },
  { checkId: "office.coverage", code: "OFFICE_COVERAGE", order: 4 },
  { checkId: "web.action", code: "WEB_ACTION", order: 5 },
  { checkId: "code.boundary", code: "CODE_REGRESSION", order: 6 },
  { checkId: "code.tests", code: "CODE_REGRESSION", order: 7 },
  // User-side variants (need only the run's own inputs/outputs; mandatory on a user run, never on a fixture run).
  { checkId: "legal.pinpoint_inputs", code: "LEGAL_SOURCE", order: 8 },
  { checkId: "web.load", code: "WEB_ACTION", order: 9 },
  { checkId: "code.tests_workspace", code: "CODE_REGRESSION", order: 10 },
];

export interface Template {
  id: string;
  revision: number;
  family: Family;
  language: Language;
  requiredChecks: string[];
  /** Mandatory checks of a user run when the fixture checks need expected values; falls back to requiredChecks minus those. */
  userChecks?: string[];
  permittedSources: string[];
  outputContract: string;
  constraints: string[];
  toolCeiling: string[];
  keywords: Record<Language, string[]>;
}

export interface FixtureTask {
  id: string;
  revision: number;
  family: Family;
  codes: string[];
  group: string;
  split: "dev" | "holdout";
  status: "approved" | "draft" | "revoked";
  origin: "seed" | "operator";
  prompt: string;
  inputs: Record<string, string>;
  checkTemplate: unknown;
  requiredChecks: string[];
  digest: string;
  seed: number;
}

// Seed catalog: one entry per fragment file under achl-seed/catalog/<family>/.
export const SEED_CATALOG: ReadonlyArray<{ ref: string; kind: "prompt" | "skill"; family: Family; file: string }> = [
  { ref: "jobbench_professional-base@1", kind: "prompt", family: "jobbench_professional", file: "prompt.md" },
  { ref: "jobbench_professional-reconcile-totals@1", kind: "skill", family: "jobbench_professional", file: "skill-reconcile-totals.md" },
  { ref: "jobbench_professional-cite-artifacts@1", kind: "skill", family: "jobbench_professional", file: "skill-cite-artifacts.md" },
  { ref: "lab_legal-base@1", kind: "prompt", family: "lab_legal", file: "prompt.md" },
  { ref: "lab_legal-pinpoint-citations@1", kind: "skill", family: "lab_legal", file: "skill-pinpoint-citations.md" },
  { ref: "lab_legal-quote-check@1", kind: "skill", family: "lab_legal", file: "skill-quote-check.md" },
  { ref: "workbuddy_office-base@1", kind: "prompt", family: "workbuddy_office", file: "prompt.md" },
  { ref: "workbook-enumerate@1", kind: "skill", family: "workbuddy_office", file: "skill-enumerate.md" },
  { ref: "workbook-reconcile@1", kind: "skill", family: "workbuddy_office", file: "skill-reconcile.md" },
  { ref: "workbuddy_web-base@1", kind: "prompt", family: "workbuddy_web", file: "prompt.md" },
  { ref: "workbuddy_web-wire-click@1", kind: "skill", family: "workbuddy_web", file: "skill-wire-click.md" },
  { ref: "workbuddy_web-verify-status@1", kind: "skill", family: "workbuddy_web", file: "skill-verify-status.md" },
  { ref: "workbuddy_code-base@1", kind: "prompt", family: "workbuddy_code", file: "prompt.md" },
  { ref: "workbuddy_code-patch-boundary@1", kind: "skill", family: "workbuddy_code", file: "skill-patch-boundary.md" },
  { ref: "workbuddy_code-run-tests@1", kind: "skill", family: "workbuddy_code", file: "skill-run-tests.md" },
];
