//! Each pass receives the same evidence, no previous verdicts or solver reasoning.
use super::{
    coverage::{Report, assess, merge_partition},
    repair::Failure,
    semantic::{REVIEW, Review},
};
use crate::{
    adaptive::semantic::{Auxiliary, Metrics, Phase},
    provider::ModelProvider,
};
use std::collections::{BTreeMap, BTreeSet};
impl Review {
    pub(super) async fn review_pass<P: ModelProvider>(
        &self,
        aux: &mut Auxiliary<'_, P>,
        stats: &mut Metrics,
        claims: &[&str],
        requirements: &[&str],
        parts: &[Vec<&str>],
        has_files: bool,
        challenge: bool,
    ) -> Result<(), Failure> {
        stats.supported = 0;
        stats.unsupported = 0;
        stats.contradicted = 0;
        stats.missing_requirements = 0;
        let prompt = if challenge {
            format!(
                "Search independently for counterexamples, exceptions, superseded clauses, wrong actors and scope errors. Abstain with unsupported if uncertain. {REVIEW}"
            )
        } else {
            REVIEW.to_owned()
        };
        let mut all = Report {
            claims: vec![],
            covered: vec![],
        };
        let mut coverage = BTreeSet::new();
        for (batch, items) in claims.chunks(super::semantic::GROUP).enumerate() {
            let mut merged = BTreeMap::new();
            for (index, sources) in parts.iter().enumerate() {
                let payload = serde_json::json!({"requirements":requirements,"sources":sources,"origins":self.origins,"claims":items,"partition":index,"partitions":parts.len()});
                let report = aux
                    .ask::<Report>(
                        &prompt,
                        payload,
                        stats,
                        if challenge {
                            Phase::Adversarial
                        } else {
                            Phase::Verification
                        },
                    )
                    .await
                    .map_err(Failure::global)?;
                merge_partition(
                    report,
                    items,
                    sources,
                    requirements.len(),
                    &mut merged,
                    &mut coverage,
                )?;
            }
            for mut v in merged.into_values() {
                v.id += batch * super::semantic::GROUP;
                all.claims.push(v);
            }
        }

        all.covered = coverage.into_iter().collect();
        assess(all, &self.sources, claims, has_files, requirements, stats)
    }
}
