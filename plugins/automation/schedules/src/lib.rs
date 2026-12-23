mod errors;
pub mod events;
mod recurrence;
mod routes;
pub mod schema;
mod service;
mod tools;

use chrono_tz::Tz;
use rust_embed::Embed;
use tanuki::clock::{iso_format, utc_now};
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;

use crate::events::{ScheduleTriggered, WakeRequested};
use crate::schema::{SCHEDULE_PREFIX, ScheduleTiming, bot_prefix};
use crate::service::ScheduleService;
use crate::tools::ScheduleTool;

pub use crate::recurrence::Recurrence;

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("schedules", roles(Observer, TurnSource, DashboardFrontend))]
#[derive(Default)]
pub struct Schedules;

#[async_trait]
impl Plugin for Schedules {
    fn permissions(&self) -> Vec<ToolPermission> {
        ScheduleTool::permissions()
    }

    async fn load_schedules(&self, db: &Db) -> Result<Vec<Schedule>> {
        service::list_schedules(db, None).await
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn turn(&self, scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        let schedules = scope.get::<ScheduleService>().await?;
        Ok(PluginTurn::default().tool(Arc::new(ScheduleTool::new(schedules))))
    }
}

impl DashboardFrontend for Schedules {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

#[async_trait]
impl Observer for Schedules {
    fn supports_external_delivery(&self) -> bool {
        true
    }

    async fn refuses(
        &self,
        _scope: &Scope,
        _bot: &Bot,
        draft: &SubscriptionCreate,
    ) -> Result<Option<String>> {
        let now = utc_now();
        let refuse = |reason: &str| Ok(Some(reason.to_owned()));

        let Ok(timing) = ScheduleTiming::from_filter(&draft.filter) else {
            return refuse(
                "use equals for run_at with an offset or a five-field cron and optional IANA timezone",
            );
        };

        if timing.run_at.is_some_and(|run_at| run_at <= now) {
            return refuse("choose a future run_at");
        }

        let first = timing.next_after(now)?;

        if draft.expires_at.is_some_and(|expires_at| expires_at <= first) {
            return refuse("set an expiry with a time zone after the first scheduled run");
        }

        Ok(None)
    }
}

#[async_trait]
impl TurnSource for Schedules {
    fn show_instructions_to_editors(&self) -> bool {
        true
    }

    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        let Some(fired) = event.on::<ScheduleTriggered>() else {
            return Ok(None);
        };
        let Some(subscription_id) = fired.subscription_ids.first() else {
            return Ok(None);
        };

        if !scope.get::<ScheduleService>().await?.can_run(bot, *subscription_id).await? {
            return Ok(None);
        }

        let trigger = if fired.manual { "Manual run" } else { "Scheduled run" };
        let local = iso_format(&fired.at.with_timezone(&fired.timezone.parse().unwrap_or(Tz::UTC)));
        let context = format!("{trigger} for {local} ({}).", fired.timezone);

        Ok(Some(TurnInput {
            steerable: false,
            ..TurnInput::new(context, "Carry out the saved subscription instruction now.")
        }))
    }

    async fn initiator(&self, _scope: &Scope, _event: &Occurrence) -> Result<Option<TurnInitiator>> {
        Ok(None)
    }
}

#[hooks]
impl Schedules {
    #[hook(
        when = |event| event.event_type == ScheduleTriggered::NAME,
        partition = |event| bot_prefix(event.bot_id)
    )]
    async fn start(&self, event: On<BotSubscriptionCreated>, schedules: Dep<ScheduleService>) -> Result {
        schedules.start(event.bot_id, event.subscription_id).await
    }

    #[hook]
    async fn wake(&self, event: On<WakeRequested>, schedules: Dep<ScheduleService>) -> Result {
        schedules.wake(event.subscription_id, event.at).await
    }

    #[hook(
        when = |event| event.event_type == ScheduleTriggered::NAME,
        partition = |event| bot_prefix(event.bot_id)
    )]
    async fn stop(&self, event: On<BotSubscriptionDeleted>, schedules: Dep<ScheduleService>) -> Result {
        schedules.sync_bot(event.bot_id).await
    }

    #[hook(partition = |event| bot_prefix(event.bot_id))]
    async fn remove_bot(&self, event: On<BotDeleted>, schedules: Dep<ScheduleService>) -> Result {
        schedules.sync_bot(event.bot_id).await
    }

    #[hook(when = |event| event.name.starts_with(SCHEDULE_PREFIX))]
    async fn fire(&self, event: On<ScheduleFired>, schedules: Dep<ScheduleService>) -> Result {
        schedules.fire(&event.name, event.at).await
    }
}
