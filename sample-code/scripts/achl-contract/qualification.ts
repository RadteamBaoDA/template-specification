import { classifyRisk, finalDecision, type EvidenceDecision } from "../../app/achl/releases.js";
import { parseEvidence } from "../../app/achl/internal-api.js";
import type { Json, Staged } from "./stage.js";

// Evidence (D-5) is decided by the learner's qualify module; the risk class and the final combination are the BE's.
export function qualification(input: Json): Staged {
  return {
    py: { op: "qualification_case", input },
    done(py) {
      const policyVersion: string = input.policy?.version ?? "unversioned";
      const { evaluationId, ...ev } = (py ?? {}) as Json;
      const unavailable: EvidenceDecision = { decision: "hold", policyValid: true, evidenceSource: "none", reasonCodes: ["EVIDENCE_UNAVAILABLE"] };
      let evidence = unavailable;
      if (py && !py.error) {
        // the BE rechecks the learner's evidence exactly as the candidates route does; a throw fails closed
        try {
          evidence = parseEvidence(ev);
        } catch {
          evidence = unavailable;
        }
      }
      const reply = finalDecision(classifyRisk(input.effectiveDiff ?? []), evidence);
      return { ...reply, evaluationId: evaluationId ?? `eval-unavailable-${Math.random().toString(36).slice(2)}`, policyVersion };
    },
  };
}
