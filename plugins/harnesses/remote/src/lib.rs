mod calls;
mod credential;
mod dispatcher;
mod errors;
mod lease;
mod preparation;
mod receipts;
mod record;
mod routes;
mod schema;
mod settings;
mod skills;
mod turn;

use std::time::Duration;

use indexmap::IndexSet;
use secrecy::SecretString;
use tanuki::hooks::Owner;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessKind, HarnessResult, IsolationPolicy};
use tanuki::settings::from_env;
use tanuki::turn::HarnessTurn;
use tokio::time::timeout;

use crate::dispatcher::Dispatcher;
use crate::errors::DispatchError;
use crate::lease::Requirements;
use crate::preparation::prepare;
use crate::record::TurnRecord;
use crate::settings::DeployedRuntimes;
use crate::turn::RemoteTurn;

pub use crate::settings::{RuntimePool, RuntimeSettings};

#[plugin(roles(Runtime))]
pub struct RemoteHarness {
    dispatcher: Arc<Dispatcher>,
    described: Vec<ModelChoice>,
}

impl RemoteHarness {
    pub fn new(settings: RuntimeSettings) -> Result<Self> {
        settings.check()?;
        Ok(Self { dispatcher: Arc::new(Dispatcher::new(settings)), described: Vec::new() })
    }

    pub fn from_env() -> Result<Vec<Self>> {
        let deployed: DeployedRuntimes = from_env("TANUKI_")?;
        deployed.runtimes.into_iter().map(Self::new).collect()
    }

    pub fn describe(mut self, models: impl IntoIterator<Item = ModelChoice>) -> Result<Self> {
        for model in models {
            if !self.offered().contains(&&model.model_id) {
                let reason = format!("{} describes {:?}, which no pool offers", self.name(), model.model_id);
                return Err(PluginError::registration(reason).into());
            }
            self.described.push(model);
        }

        Ok(self)
    }

    fn settings(&self) -> &RuntimeSettings {
        &self.dispatcher.settings
    }

    fn offered(&self) -> IndexSet<&String> {
        self.settings().pools.iter().flat_map(|pool| &pool.models).collect()
    }

    fn choice(&self, model: &str) -> ModelChoice {
        let described = self.described.iter().find(|choice| choice.model_id == model);

        described.cloned().unwrap_or_else(|| ModelChoice {
            model_id: model.to_owned(),
            name: model.to_owned(),
            summary: format!("Hosted by {}", self.name()),
            best_for: "Remote turns".to_owned(),
            alternatives: Vec::new(),
            deprecated: false,
        })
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

    fn minimum(&self) -> IsolationPolicy {
        self.settings().minimum
    }

    fn worker_tokens(&self) -> Vec<SecretString> {
        self.settings().pools.iter().map(|pool| pool.token.clone()).collect()
    }

    fn models(&self) -> Vec<ModelChoice> {
        self.offered().into_iter().map(|model| self.choice(model)).collect()
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        let settings = self.settings();
        let mut record = TurnRecord::new(turn, settings.name(), settings.resumable())?;

        if let Some(result) = record.restore()? {
            return Ok(result);
        }

        let requirements = Requirements {
            model: turn.model.choice.model_id.clone(),
            person: turn.context.initiator_user_id,
            computer: turn.computer.clone(),
        };
        let policy = settings.minimum.and(turn.context.bot.config.isolation);
        let asked = policy.timeout_seconds.map(|seconds| Duration::from_secs(seconds.into()));
        let limit = asked.map_or(turn.timeout, |asked| asked.min(turn.timeout));
        let mut offer = self.dispatcher.offer(turn.journal.request_id(), requirements)?;

        let work = async {
            let preparing = offer.unless_revoked(prepare(turn, &record));
            let notes = timeout(limit, preparing).await.map_err(|_| DispatchError::Unprepared)???;

            offer.announce();
            let claim = timeout(limit, offer.claimed()).await.map_err(|_| DispatchError::Unclaimed)??;
            let remote = RemoteTurn::new(turn, &self.dispatcher, offer, record, notes);

            timeout(limit, remote.run(claim, limit.as_secs_f64()))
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

    #[hook(when = |turn| turn.reason == TurnSkipReason::Stopped)]
    async fn stop_worker(&self, stopped: On<BotTurnSkipped>) -> Result {
        if let Some(request_id) = stopped.envelope().causation_id {
            self.dispatcher.stop(request_id);
        }

        Ok(())
    }
}
