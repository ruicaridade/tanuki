mod budget;
mod calls;
mod credential;
mod dispatcher;
mod errors;
mod files;
mod lease;
mod receipts;
mod record;
mod routes;
mod schema;
mod settings;
mod skills;
mod turn;

use std::collections::HashSet;

use secrecy::SecretString;
use tanuki::hooks::Owner;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessKind, HarnessResult};
use tanuki::settings::from_env;
use tanuki::turn::HarnessTurn;
use tokio::time::{Instant, timeout_at};

use crate::dispatcher::Dispatcher;
use crate::errors::DispatchError;
use crate::lease::Requirements;
use crate::record::TurnRecord;
use crate::settings::DeployedRuntimes;
use crate::turn::RemoteTurn;

pub use crate::budget::TransferBudget;
pub use crate::settings::{RuntimePool, RuntimeSettings};

#[plugin(roles(Runtime))]
pub struct RemoteHarness {
    dispatcher: Arc<Dispatcher>,
}

impl RemoteHarness {
    pub fn new(settings: RuntimeSettings) -> Result<Self> {
        Self::with_budget(settings, TransferBudget::default())
    }

    pub fn with_budget(settings: RuntimeSettings, budget: TransferBudget) -> Result<Self> {
        settings.check()?;
        Ok(Self { dispatcher: Arc::new(Dispatcher::new(settings, budget)) })
    }

    pub fn from_env() -> Result<Vec<Self>> {
        let deployed: DeployedRuntimes = from_env("TANUKI_")?;
        let budget = TransferBudget::new(deployed.runtime_transfer_bytes);

        deployed.runtimes.into_iter().map(|settings| Self::with_budget(settings, budget.clone())).collect()
    }

    fn settings(&self) -> &RuntimeSettings {
        &self.dispatcher.settings
    }
}

impl Owner for RemoteHarness {
    fn name(&self) -> &str {
        self.settings().name()
    }
}

impl Plugin for RemoteHarness {
    fn routes(&self) -> OpenApiRouter {
        routes::router(self.dispatcher.clone())
    }
}

#[async_trait]
impl Runtime for RemoteHarness {
    fn worker_harness(&self) -> Option<HarnessKind> {
        Some(self.settings().harness)
    }

    fn worker_tokens(&self) -> Vec<SecretString> {
        self.settings().pools.iter().map(|pool| pool.token.clone()).collect()
    }

    fn models(&self) -> Vec<ModelChoice> {
        let mut offered = HashSet::new();
        let models = self.settings().pools.iter().flat_map(|pool| &pool.models);

        models
            .filter(|model| offered.insert(*model))
            .map(|model| ModelChoice {
                model_id: model.clone(),
                name: model.clone(),
                summary: format!("Hosted by {}", self.name()),
                best_for: "Remote turns".to_owned(),
                alternatives: Vec::new(),
                deprecated: false,
            })
            .collect()
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        let settings = self.settings();
        let mut record = TurnRecord::new(turn, settings.name(), settings.resumable())?;

        if let Some(result) = record.restore()? {
            return Ok(result);
        }

        let requirements = Requirements {
            model: turn.model.choice.model_id.clone(),
            policies: [settings.minimum, turn.context.bot.config.isolation],
            timeout: turn.timeout,
            person: turn.context.initiator_user_id,
        };
        let limit = requirements.time_limit();
        let deadline = Instant::now() + limit;
        let mut offer = self.dispatcher.offer(turn.journal.request_id(), requirements)?;

        let work = async {
            let claim =
                timeout_at(deadline, offer.claimed()).await.map_err(|_| DispatchError::Unclaimed)??;
            let remote = RemoteTurn::new(turn, &self.dispatcher, offer, record);

            timeout_at(deadline, remote.run(claim, limit.as_secs_f64()))
                .await
                .map_err(|_| DispatchError::Refused("The turn exceeded its time limit"))?
        };
        turn.journal.rest(work).await
    }

    async fn drain(&self) -> Result {
        self.dispatcher.drain().await;
        Ok(())
    }
}

#[hooks]
impl RemoteHarness {
    #[hook]
    async fn resume_worker(&self, decision: On<ApprovalDecided>) -> Result {
        self.dispatcher.settle_approval(&decision.approval_id.to_string());
        Ok(())
    }
}
