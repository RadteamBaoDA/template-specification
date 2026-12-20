use super::{
    candidate::{self, Branch},
    workspace::Snapshot,
};
use crate::provider::{ModelProvider, ProviderRequest};
use tokio_util::sync::CancellationToken;
pub(crate) async fn run<P: ModelProvider>(
    provider: &P,
    requests: Vec<ProviderRequest>,
    snapshot: &Snapshot<'_>,
    budget: &crate::achl::ContextBudgetConfig,
    limit: Option<u64>,
    cost_limit: Option<f64>,
    cancel: &CancellationToken,
) -> Result<Vec<Branch>, String> {
    let workers = requests
        .into_iter()
        .map(|req| {
            let mut fork = provider
                .fork()
                .ok_or("provider cannot fork for parallel refinement")?;
            let token = cancel.child_token();
            Ok::<_, String>(async move {
                candidate::run(&mut fork, req, snapshot, budget, limit, cost_limit, token).await
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(futures_util::future::join_all(workers).await)
}
