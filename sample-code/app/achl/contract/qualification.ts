import { classifyRisk, finalDecision, type EvidenceDecision } from "../releases.js";
import type { Json, Staged } from "./stage.js";

// Evidence (D-5) is decided by the learner's qualify module; the risk class and the final combination are the BE's.
export function qualification(input: Json): Staged {
  return {
    py: { op: "qualification_case", input },
    done(py) {
      const policyVersion: string = input.policy?.version ?? "unversioned";
      const { evaluationId, ...ev } = (py ?? {}) as Json;
      const evidence: EvidenceDecision = py && !py.error
        ? (ev as EvidenceDecision)
        : { decision: "hold", policyValid: true, evidenceSource: "none", reasonCodes: ["EVIDENCE_UNAVAILABLE"] };
      const reply = finalDecision(classifyRisk(input.effectiveDiff ?? []), evidence);
      return { ...reply, evaluationId: evaluationId ?? `eval-unavailable-${Math.random().toString(36).slice(2)}`, policyVersion };
    },
  };
}
