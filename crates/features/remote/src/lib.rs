mod accounts;
mod calls;
mod credential;
mod dispatcher;
mod errors;
mod events;
mod lease;
mod models;
mod preparation;
mod queries;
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
use tanuki::http::Router;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessResult, IsolationPolicy};
use tanuki::settings::from_env;
use tanuki::turn::{ControlStopped, HarnessTurn};
use tokio::time::timeout;

use crate::accounts::Accounts;
use crate::dispatcher::Dispatcher;
use crate::errors::DispatchError;
use crate::lease::Requirements;
use crate::models::AccountState;
use crate::preparation::prepare;
use crate::record::TurnRecord;
use crate::settings::DeployedRuntimes;
use crate::turn::RemoteTurn;

pub use crate::settings::{RuntimePool, RuntimeSettings};

const SESSION_FORMAT: &str = "pydantic-ai";

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin(roles(Runtime, HealthSource))]
pub struct RemoteHarness {
    dispatcher: Arc<Dispatcher>,
}

impl RemoteHarness {
    pub fn new(settings: RuntimeSettings) -> Result<Self> {
        settings.check()?;
        Ok(Self { dispatcher: Arc::new(Dispatcher::new(settings)) })
    }

    pub fn from_env() -> Result<Vec<Self>> {
        let deployed: DeployedRuntimes = from_env("TANUKI_")?;
        deployed.runtimes.into_iter().map(Self::new).collect()
    }

    fn settings(&self) -> &RuntimeSettings {
        &self.dispatcher.settings
    }

    async fn check_account(&self, turn: &HarnessTurn) -> Result {
        let Some(kind) = self.dispatcher.account() else {
            return Ok(());
        };
        let account =
            queries::find_account(turn.journal.db(), &self.settings().name, turn.context.bot.id).await?;

        if account.is_some_and(|account| account.state == AccountState::SignedIn) {
            return Ok(());
        }

        Err(ControlStopped::new(format!(
            "I'm not signed in to {}. My owner can sign me in on my page in the dashboard.",
            kind.name
        ))
        .into())
    }
}

impl Owner for RemoteHarness {
    fn name(&self) -> &str {
        &self.settings().name
    }
}

impl Plugin for RemoteHarness {
    fn schema_name(&self) -> &str {
        "remote"
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> Router {
        routes::router(self.dispatcher.clone())
    }
}

#[async_trait]
impl Runtime for RemoteHarness {
    fn session_format(&self) -> Option<&'static str> {
        Some(SESSION_FORMAT)
    }

    fn minimum(&self) -> IsolationPolicy {
        self.settings().minimum
    }

    fn worker_tokens(&self) -> Vec<SecretString> {
        self.settings().pools.iter().map(|pool| pool.token.clone()).collect()
    }

    fn models(&self) -> Vec<ModelChoice> {
        let named: IndexSet<_> = self.settings().pools.iter().flat_map(|pool| &pool.models).collect();
        named.into_iter().map(|model| model.as_str().into()).collect()
    }

    fn allows_offer(&self, pool: &str, model: &str) -> bool {
        self.settings().pools.iter().any(|known| known.id() == pool && known.allows(model))
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        let settings = self.settings();
        let mut record = TurnRecord::new(turn, &settings.name)?;

        if let Some(result) = record.restore()? {
            return Ok(result);
        }

        self.check_account(turn).await?;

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

#[async_trait]
impl HealthSource for RemoteHarness {
    fn part(&self) -> Part {
        Part::named(PartKind::Worker, &self.settings().name)
    }

    async fn health(&self, _scope: &Scope) -> Result<PartHealth> {
        Ok(self.dispatcher.health())
    }
}

#[hooks]
impl RemoteHarness {
    #[hook]
    async fn resume_worker(&self, ended: On<dyn WaitEnded>) -> Result {
        self.dispatcher.end_wait(&ended.topic());
        Ok(())
    }

    #[hook]
    async fn forget_account(&self, deleted: On<BotDeleted>, accounts: Dep<Accounts>) -> Result {
        accounts.sign_out(&self.settings().name, deleted.bot_id).await
    }

    #[hook(when = |turn| turn.reason == TurnSkipReason::Stopped)]
    async fn stop_worker(&self, stopped: On<BotTurnSkipped>) -> Result {
        if let Some(request_id) = stopped.envelope().causation_id {
            self.dispatcher.stop(request_id);
        }

        Ok(())
    }
}
