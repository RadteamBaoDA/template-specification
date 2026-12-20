//! Bounded, localized repair policy and hints.
#[derive(Debug)]
pub(crate) struct Failure {
    pub code: &'static str,
    pub index: Option<usize>,
    pub artifact: Option<String>,
}
impl Failure {
    pub(super) fn at(code: &'static str, index: usize) -> Self {
        Self {
            code,
            index: Some(index),
            artifact: None,
        }
    }
    pub(super) fn global(code: &'static str) -> Self {
        Self {
            code,
            index: None,
            artifact: None,
        }
    }
    pub(super) fn locate(mut self, ranges: &[(std::ops::Range<usize>, &String)]) -> Self {
        if self.code != "MISSING_REQUIREMENT"
            && let Some(id) = self.index
            && let Some((range, name)) = ranges.iter().find(|(range, _)| range.contains(&id))
        {
            self.artifact = Some((*name).clone());
            self.index = Some(id - range.start);
        }
        self
    }
    pub fn repairable(&self) -> bool {
        matches!(
            self.code,
            "UNSUPPORTED_CLAIM"
                | "CONTRADICTED_CLAIM"
                | "MISSING_REQUIREMENT"
                | "NUMERIC_CONTRADICTION"
                | "TEMPORAL_CONTRADICTION"
                | "UNIT_MISMATCH"
                | "SUPERSEDED_EVIDENCE"
                | "BUSINESS_RULE_FAILED"
                | "FACT_MISMATCH"
                | "INVALID_DATE"
                | "INVALID_NUMBER"
                | "INVALID_ARITHMETIC"
        )
    }
    pub fn hint(&self) -> String {
        let kind = if self.code == "BUSINESS_RULE_FAILED" {
            "assertion"
        } else if self.code == "MISSING_REQUIREMENT" {
            "requirement"
        } else {
            "claim"
        };
        format!(
            "{} at {kind} {} (one-based). Reconcile it with the evidence or explicitly qualify the unsupported statement. Retain verified content.",
            self.code,
            self.index.unwrap_or(0) + 1
        )
    }
}
