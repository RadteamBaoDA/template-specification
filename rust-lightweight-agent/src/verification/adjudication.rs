//! Unanimity is mandatory. Ambiguous or ungrounded conclusions cannot pass by score.
use super::repair::Failure;
pub(super) fn accept(
    result: Result<(), Failure>,
    stats: &mut crate::adaptive::semantic::Metrics,
) -> Result<(), Failure> {
    stats.abstained = result.as_ref().is_err_and(|e| {
        matches!(
            e.code,
            "UNSUPPORTED_CLAIM" | "SOURCE_CONFLICT" | "MISSING_REQUIREMENT"
        )
    });
    result
}
