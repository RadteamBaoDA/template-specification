//! Validate verdict identity, supporting quotes and coverage across partitions.
use super::{consistency::fact, repair::Failure};
use crate::adaptive::semantic::Metrics;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
pub(super) fn requirement_matches(requirement: &str, claim: &str) -> bool {
    let req = requirement.to_lowercase();
    let Some((_, field, _)) = fact(&req) else {
        return true;
    };
    claim.to_lowercase().contains(field)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    pub(super) claims: Vec<Verdict>,
    pub(super) covered: Vec<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Verdict {
    pub(super) id: usize,
    status: Status,
    source: Option<usize>,
    quote: Option<String>,
    calculation: Option<String>,
    #[serde(default)]
    requirements: Vec<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Supported,
    Contradicted,
    #[serde(alias = "insufficient_evidence", alias = "not_applicable")]
    Unsupported,
    #[serde(alias = "ambiguous")]
    Conflict,
}

pub(super) fn assess(
    report: Report,
    sources: &[String],
    claims: &[&str],
    acknowledgment: bool,
    requested: &[&str],
    metrics: &mut Metrics,
) -> Result<(), Failure> {
    let count = claims.len();
    let requirements = requested.len();
    let mut seen = BTreeSet::new();
    let mut failure = None;
    let mut linked = BTreeSet::new();
    for v in report.claims {
        if v.id >= count || !seen.insert(v.id) {
            return Err(Failure::global("INVALID_REVIEW"));
        }
        let code = match v.status {
            Status::Supported => {
                let evidence = v.source.and_then(|i| sources.get(i));
                if !v.quote.as_deref().is_some_and(|q| {
                    q.trim().chars().count() >= 4
                        && evidence.is_some_and(|s| {
                            s.contains(q)
                                && ((acknowledgment && v.id == 0 && claims[0] == "done")
                                    || (v.source != Some(0)
                                        && super::numeric::derived(
                                            claims[v.id],
                                            q,
                                            &sources[0],
                                            v.calculation.as_deref(),
                                        ))
                                    || super::claims::grounded(
                                        claims[v.id],
                                        q,
                                        s,
                                        v.source == Some(0),
                                    ))
                        })
                }) {
                    metrics.unsupported += 1;
                    "UNSUPPORTED_CLAIM"
                } else {
                    if v.requirements.iter().any(|&i| i >= requirements) {
                        return Err(Failure::global("INVALID_REVIEW"));
                    }
                    linked.extend(
                        v.requirements
                            .into_iter()
                            .filter(|&i| requirement_matches(requested[i], claims[v.id])),
                    );
                    metrics.supported += 1;
                    continue;
                }
            }
            Status::Contradicted => {
                metrics.contradicted += 1;
                "CONTRADICTED_CLAIM"
            }
            Status::Unsupported => {
                metrics.unsupported += 1;
                "UNSUPPORTED_CLAIM"
            }
            Status::Conflict => {
                metrics.contradicted += 1;
                "SOURCE_CONFLICT"
            }
        };
        failure.get_or_insert(Failure::at(code, v.id));
    }
    if seen.len() != count {
        return Err(Failure::global("INVALID_REVIEW"));
    }
    let coverage = report.covered.iter().copied().collect::<BTreeSet<_>>();
    if coverage.len() != report.covered.len() || coverage.iter().any(|id| *id >= requirements) {
        return Err(Failure::global("INVALID_REVIEW"));
    }
    let coverage = if requirements > 1 {
        coverage.intersection(&linked).copied().collect()
    } else {
        coverage
    };
    metrics.missing_requirements = requirements - coverage.len();
    if let Some(i) = (0..requirements).find(|id| !coverage.contains(id)) {
        failure.get_or_insert(Failure::at("MISSING_REQUIREMENT", i));
    }
    failure.map_or(Ok(()), Err)
}

pub(super) fn merge_partition(
    report: Report,
    items: &[&str],
    sources: &[&str],
    requirements: usize,
    merged: &mut BTreeMap<usize, Verdict>,
    coverage: &mut BTreeSet<usize>,
) -> Result<(), Failure> {
    let mut seen = BTreeSet::new();
    let unique = report.covered.iter().copied().collect::<BTreeSet<_>>();
    if report.claims.len() != items.len()
        || unique.len() != report.covered.len()
        || unique.iter().any(|&i| i >= requirements)
    {
        return Err(Failure::global("INVALID_REVIEW"));
    }
    let mut links = BTreeSet::new();
    for mut v in report.claims {
        if v.id >= items.len()
            || !seen.insert(v.id)
            || v.requirements.iter().any(|i| !unique.contains(i))
        {
            return Err(Failure::global("INVALID_REVIEW"));
        }
        if matches!(v.status, Status::Supported) {
            if !v.source.and_then(|id| sources.get(id)).is_some_and(|s| {
                v.quote
                    .as_deref()
                    .is_some_and(|q| q.trim().chars().count() >= 4 && s.contains(q))
            }) {
                v.status = Status::Unsupported;
                v.requirements.clear();
            } else {
                links.extend(v.requirements.iter().copied());
                if requirements == 1 {
                    links.insert(0);
                }
            }
        }
        if let Some(old) = merged.get_mut(&v.id) {
            match (&old.status, &v.status) {
                (Status::Conflict | Status::Contradicted, _) | (_, Status::Unsupported) => continue,
                (Status::Supported, Status::Supported) => {
                    old.requirements.extend(v.requirements);
                    continue;
                }
                _ => {}
            }
        }
        merged.insert(v.id, v);
    }
    coverage.extend(unique.intersection(&links).copied());
    Ok(())
}
