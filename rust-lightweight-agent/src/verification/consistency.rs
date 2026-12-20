//! Detect contradictory statements across claims, documents and effective dates.
use super::{numeric::scalar, temporal::date};
use rust_decimal::Decimal;
use time::Date;
// A dated entry is an explicit effective version: YYYY-MM-DD | field: value.
pub(super) fn fact(line: &str) -> Option<(Option<Date>, &str, (Decimal, &str))> {
    let (effective, body) = match line.split_once('|') {
        Some((d, body)) => (Some(date(d.trim())?), body),
        None => (None, line),
    };
    let (field, value) = body
        .rsplit_once(':')
        .or_else(|| body.rsplit_once(" is "))
        .or_else(|| body.rsplit_once(" là "))?;
    let field = field.trim();
    let field = ["check ", "verify ", "confirm ", "kiểm tra "]
        .iter()
        .find_map(|prefix| field.strip_prefix(prefix))
        .unwrap_or(field);
    if field.is_empty() || field.len() > 96 {
        return None;
    }
    Some((effective, field, scalar(value.trim_end_matches('.'))?))
}

pub(super) fn inconsistent(claims: &[&str]) -> Option<usize> {
    let mut seen = std::collections::BTreeMap::new();
    for (id, claim) in claims.iter().enumerate() {
        let lower = claim.to_lowercase();
        if let Some((as_of, key, (n, unit))) = fact(&lower) {
            let value = (n, unit.to_owned());
            if seen
                .insert((as_of, key.to_owned()), value.clone())
                .is_some_and(|old| old != value)
            {
                return Some(id);
            }
        }
    }
    None
}

// Each fact points back to a specific observation and line. Index once per
// observation and reuse across every candidate, claim batch and repair.
#[derive(Default)]
pub(super) struct EvidenceGraph {
    fields: std::collections::BTreeMap<String, Vec<Fact>>,
}
struct Fact {
    origin: (usize, usize),
    effective: Option<Date>,
    value: (Decimal, String),
}
impl EvidenceGraph {
    pub fn observe(&mut self, source: usize, text: &str) {
        for (line_id, line) in text.lines().enumerate() {
            for part in super::claims::atomic(line) {
                let body = part.to_lowercase();
                if let Some((effective, name, (number, unit))) = fact(&body) {
                    self.fields.entry(name.into()).or_default().push(Fact {
                        origin: (source, line_id + 1),
                        effective,
                        value: (number, unit.into()),
                    });
                }
            }
        }
    }
    pub fn contradiction(&self, claim: &str) -> Option<&'static str> {
        let claim = claim.to_lowercase();
        if let Some(code) =
            super::temporal::compare(&claim).or_else(|| super::numeric::compare(&claim))
        {
            return Some(code);
        }
        let (as_of, key, value) = fact(&claim)?;

        let all = self.fields.get(key)?;
        let applicable = all
            .iter()
            .filter(|v| as_of.is_none_or(|cutoff| v.effective.is_none_or(|d| d <= cutoff)));
        let Some(latest) = applicable.clone().map(|v| v.effective).max() else {
            return Some("NO_EFFECTIVE_VERSION");
        };
        let mut current = applicable
            .clone()
            .filter(|v| v.effective.is_none() || v.effective == latest);
        let first = current.next()?;
        let expected = &first.value;
        if current.any(|v| v.value != *expected) {
            return Some("SOURCE_CONFLICT");
        }
        if expected.1 != value.1 {
            return Some("UNIT_MISMATCH");
        }
        if expected.0 != value.0 {
            if applicable
                .clone()
                .any(|v| v.effective < latest && v.value.0 == value.0 && v.value.1 == value.1)
            {
                return Some("SUPERSEDED_EVIDENCE");
            }
            return Some("FACT_MISMATCH");
        }
        None
    }
    pub fn origins(&self) -> usize {
        self.fields
            .values()
            .flatten()
            .map(|f| f.origin)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }
}
#[cfg(test)]
pub(super) fn contradiction(claim: &str, sources: &[String]) -> Option<&'static str> {
    let mut graph = EvidenceGraph::default();
    for (i, source) in sources.iter().enumerate() {
        graph.observe(i, source);
    }
    graph.contradiction(claim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verification::{claims::grounded, numeric::derived};
    #[test]
    fn detects_conflicts_within_one_line_and_unknown_versions() {
        assert_eq!(
            contradiction(
                "notice: 30 days",
                &["notice: 30 days; notice: 60 days".into()]
            ),
            Some("SOURCE_CONFLICT")
        );
        assert_eq!(
            contradiction(
                "2025-01-01 | notice: 60 days",
                &["2026-01-01 | notice: 60 days".into()]
            ),
            Some("NO_EFFECTIVE_VERSION")
        );
    }

    #[test]
    fn structured_and_reversed_claims_need_actual_evidence() {
        assert!(derived(
            r#"{"answer":5}"#,
            "x: 2 and y: 3",
            "sum",
            Some("2+3")
        ));
        assert!(!derived(
            r#"{"answer":6}"#,
            "x: 2 and y: 3",
            "sum",
            Some("2+4")
        ));
        assert!(!grounded(
            r#"{"answer":60}"#,
            "notice: 30 days",
            "notice: 30 days",
            false
        ));
        assert!(!grounded(
            "Alpha pays Beta",
            "Beta pays Alpha",
            "Beta pays Alpha",
            false
        ));
        assert!(!grounded(
            "Alpha may terminate",
            "Alpha may terminate",
            "Check whether Alpha may terminate",
            true
        ));
        assert!(!grounded(
            "notice: 30 days",
            "30 days",
            "notice: 30 days",
            false
        ));
        assert!(!grounded(
            "notice: 30 days",
            "notice: 30 days",
            "notice: 30 days unless amended",
            false
        ));
    }
    #[test]
    fn checked_arithmetic_and_grouping() {
        for good in [
            "(2+3)*4 = 20",
            "2 + 3 * 4 = 14",
            "1.250,75 EUR = 1,250.75 EUR",
            "1,000 USD > 900 USD",
            "2024-02-29 < 2025-01-01",
        ] {
            assert_eq!(contradiction(good, &[]), None, "{good}");
        }
        for bad in [
            "2+3*4=20",
            "1/0=1",
            "2*(3+1)=7",
            "1,000 USD < 900 USD",
            "2025-02-29",
            "1.250,75 EUR < 1,200 EUR",
            "1 USD = 1 GBP",
            "2026-Q2 < 2026-Q1",
        ] {
            assert!(contradiction(bad, &[]).is_some(), "{bad}");
        }
    }
}
