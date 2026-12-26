mod access;
mod browser;
mod code;
mod errors;
mod events;
mod fleet;
mod host;
mod isolation;
mod kubernetes;
mod line;
mod models;
mod open;
mod overview;
mod queries;
mod routes;
mod schema;
mod service;
mod settings;

use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::protocol::TurnActivity;
use tanuki::queries::activity as activities;
use tanuki::schema::workflow::{CodeIsolation, WorkflowCodePolicy};
use tanuki::secrets::SecretSeal;
use tanuki::services::{Bots, Commands, Computer, Notices};
use tanuki::tracing::warn;

pub use crate::access::Access;
use crate::browser::{BrowserTool, ControlService, HelpService};
pub use crate::errors::ComputerError;
use crate::events::{
    DiskFilled, HelpRequested, HelpSettled, RoomRequested, SleepRequested, WakeDelayed, WakeRefused,
    WakeRequested,
};
use crate::fleet::{Condition, Fleet};
pub use crate::host::{Host, Machine, MachineState, Purpose};
pub use crate::isolation::{Choice, IsolationLevel, Preference};
use crate::kubernetes::Kubernetes;
use crate::models::ComputerState;
use crate::open::OpenComputer;
pub use crate::service::ComputerService;
pub use crate::settings::ComputersSettings;

const TEND: &str = "computers.tend";
const EVERY_MINUTE: &str = "0 * * * * *";
const GIGABYTE: f64 = 1_073_741_824.0;

static MIGRATIONS: Migrator = sqlx::migrate!();

#[plugin("computers", roles(Computers, Sandbox, DashboardRoutes))]
pub struct BotComputers {
    settings: ComputersSettings,
    host: Option<Arc<dyn Host>>,
}

impl BotComputers {
    pub fn new(settings: ComputersSettings) -> Self {
        Self { settings, host: None }
    }

    pub fn on(settings: ComputersSettings, host: Arc<dyn Host>) -> Self {
        Self { host: Some(host), ..Self::new(settings) }
    }
}

impl Load for BotComputers {
    fn load() -> Result<Self> {
        Ok(Self::new(ComputersSettings::load()?))
    }
}

#[async_trait]
impl Plugin for BotComputers {
    fn permissions(&self) -> Vec<ToolPermission> {
        if self.settings.browser { BrowserTool::permissions() } else { Vec::new() }
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn schedules(&self) -> Vec<Schedule> {
        vec![Schedule::new(TEND, EVERY_MINUTE)]
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        let seal = SecretSeal::new(starting.context.settings.secret_key.as_ref());
        if !seal.available() {
            return Err(ComputerError::NoSecretKey.into());
        }

        let host = match &self.host {
            Some(host) => host.clone(),
            None => Arc::new(Kubernetes::connect(&self.settings).await?),
        };
        let fleet = Arc::new(Fleet::new(self.settings.clone(), host, seal));

        starting.supply(fleet);
        Ok(())
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        if !self.settings.browser {
            return Ok(PluginTurn::default());
        }

        let browser = BrowserTool::new(scope.get().await?, scope.get().await?);
        Ok(PluginTurn::default().tool(Arc::new(browser)))
    }
}

impl DashboardRoutes for BotComputers {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/computers", routes::router(self.settings.browser))
    }
}

impl Computers for BotComputers {
    fn open(&self, context: &Arc<Context>, wanted: ComputerUse) -> Arc<dyn Computer> {
        Arc::new(OpenComputer { context: context.clone(), wanted })
    }
}

#[async_trait]
impl Sandbox for BotComputers {
    fn workflow_code(&self) -> Option<WorkflowCodePolicy> {
        Some(WorkflowCodePolicy {
            isolation: CodeIsolation::Isolated,
            network: false,
            timeout_seconds: code::CODE_SECONDS,
        })
    }

    async fn workflow_workspace(&self, scope: &Scope) -> Result<Box<dyn Commands>> {
        let fleet = scope.get::<Fleet>().await?.into_inner();
        Ok(Box::new(code::CodeComputer::start(fleet).await?))
    }
}

#[hooks]
impl BotComputers {
    #[hook(checkpointed, partition = |event| computer_of(event.bot_id))]
    async fn wake_computer(
        &self,
        request: On<WakeRequested>,
        context: HookContext,
        fleet: Dep<Fleet>,
        computers: Dep<ComputerService>,
    ) -> Result {
        let journal = context.checkpoints()?;
        let available = journal.rest(async { Ok(fleet.host.choices().await) }).await?;
        let bot_id = request.bot_id;

        let Some(computer) = computers.find_in(bot_id, ComputerState::Starting).await? else {
            return Ok(());
        };
        let machine = match available {
            Ok(available) => computers.prepare(&computer, &available).await?,
            Err(error) => Err(error.to_string()),
        };
        let machine = match machine {
            Ok(machine) => machine,
            Err(reason) => return computers.mark_failed(bot_id, reason).await,
        };

        match journal.rest(async { Ok(fleet.start(&machine).await) }).await? {
            Ok(started) => computers.mark_awake(bot_id, &started.address).await,
            Err(reason) => {
                journal.rest(fleet.host.stop(&machine.name)).await?;
                computers.mark_failed(bot_id, format!("My computer couldn't start: {reason}")).await
            }
        }
    }

    #[hook(checkpointed, partition = |event| computer_of(event.bot_id))]
    async fn stop_computer(
        &self,
        request: On<SleepRequested>,
        context: HookContext,
        fleet: Dep<Fleet>,
        computers: Dep<ComputerService>,
        bots: Dep<dyn Bots>,
    ) -> Result {
        let bot_id = request.bot_id;
        let Some(computer) = computers.find_in(bot_id, ComputerState::Stopping).await? else {
            return Ok(());
        };
        let name = models::Computer::name(bot_id);

        let stopped = async {
            fleet.stop(&name).await?;
            if computer.erasing { fleet.host.erase(&name).await } else { Ok(()) }
        };
        context.checkpoints()?.rest(stopped).await?;

        let bot_exists = bots.find(bot_id).await?.is_some();
        computers.mark_asleep(bot_id, bot_exists).await
    }

    #[hook(checkpointed, partition = |_| "computers:room".to_owned())]
    async fn make_room(
        &self,
        _request: On<RoomRequested>,
        context: HookContext,
        fleet: Dep<Fleet>,
        computers: Dep<ComputerService>,
    ) -> Result {
        if !computers.needs_room().await? {
            return Ok(());
        }

        for candidate in computers.list_unused().await? {
            let condition = context.checkpoints()?.rest(async { Ok(fleet.condition(&candidate).await) });
            let busy = match condition.await? {
                Condition::Healthy(health) => health.attended + health.background > 0,
                Condition::Silent | Condition::Gone { .. } => false,
            };

            if !busy && computers.evict(&candidate).await? {
                return Ok(());
            }
        }

        computers.announce_delays().await
    }

    #[hook(checkpointed, silent_failure, when = |event| event.name == TEND, partition = |_| TEND.to_owned())]
    async fn tend_computers(
        &self,
        _schedule: On<ScheduleFired>,
        context: HookContext,
        fleet: Dep<Fleet>,
        computers: Dep<ComputerService>,
    ) -> Result {
        let journal = context.checkpoints()?;
        let awake = computers.list_to_examine().await?;
        let examined = journal.rest(async { Ok(fleet.examine(awake).await) }).await?;

        for (computer, condition) in &examined {
            computers.settle(computer, condition).await?;
            journal.db().commit().await?;
        }

        journal.rest(fleet.host.clean()).await
    }

    #[hook(when = |event| !event.occurrence().is::<BotTurnRequested>())]
    async fn release_computer(
        &self,
        turn: On<dyn TurnEvent>,
        computers: Dep<ComputerService>,
        fleet: Dep<Fleet>,
        help: Dep<HelpService>,
    ) -> Result {
        let Some(turn_id) = turn.envelope().causation_id else {
            return Ok(());
        };
        help.forget_turn(turn_id).await?;

        if let Some(computer) = computers.release(turn_id).await?
            && let Err(error) = fleet.line(&computer).await?.end_turn(turn_id).await
        {
            warn!(%error, bot_id = %computer.bot_id, "the turn's commands couldn't be stopped");
        }

        Ok(())
    }

    #[hook]
    async fn erase_computer(
        &self,
        deleted: On<BotDeleted>,
        computers: Dep<ComputerService>,
        control: Dep<ControlService>,
    ) -> Result {
        control.forget_bot(deleted.bot_id).await?;
        computers.forget(deleted.bot_id).await
    }

    #[hook(silent_failure, when = |event| event.name == TEND)]
    async fn tend_browsers(&self, _schedule: On<ScheduleFired>, control: Dep<ControlService>) -> Result {
        control.tend().await
    }

    #[hook]
    async fn ask_for_help(&self, asked: On<HelpRequested>, help: Dep<HelpService>) -> Result {
        help.tell_owner(&asked).await
    }

    #[hook(when = |settled| settled.expired)]
    async fn tell_nobody_came(&self, settled: On<HelpSettled>, help: Dep<HelpService>) -> Result {
        help.tell_expiry(&settled).await
    }

    #[hook]
    async fn tell_refusal(&self, refused: On<WakeRefused>, notices: Dep<dyn Notices>) -> Result {
        let text = format!("I can't use my computer. {}", refused.reason);
        notices.tell_requester(refused.occurrence(), &text, "computer").await
    }

    #[hook]
    async fn tell_delay(&self, delayed: On<WakeDelayed>, db: Db, notices: Dep<dyn Notices>) -> Result {
        let text = "Every computer is in use right now, so I'm waiting for one to become free. I'll go on \
                    by myself as soon as it does.";

        if let Some(turn_id) = delayed.envelope().causation_id {
            activities::update_turn_activity(&db, turn_id, &TurnActivity::told(text)).await?;
        }
        notices.tell_requester(delayed.occurrence(), text, "computer").await
    }

    #[hook]
    async fn tell_full_disk(&self, filled: On<DiskFilled>, notices: Dep<dyn Notices>) -> Result {
        let text = format!(
            "My computer's disk is full ({:.1} of {:.1} GB). Ask me to delete what I no longer need, or reset \
             my computer on its tab in the dashboard, which erases everything on it.",
            filled.used as f64 / GIGABYTE,
            filled.size as f64 / GIGABYTE,
        );
        notices.tell_requester(filled.occurrence(), &text, "disk").await
    }
}

fn computer_of(bot_id: Uuid) -> String {
    format!("computer:{bot_id}")
}
