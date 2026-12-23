use async_trait::async_trait;
use chrono::TimeDelta;
use rust_decimal::Decimal;
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::event::{Event, EventSink, On};
use tanuki::events::{ApprovalRequested, BotTurnRequested};
use tanuki::hooks::HookWaiting;
use tanuki::models::BotControl;
use tanuki::schema::JsonObject;
use tanuki::scope::Dep;
use tanuki::turn::{Budget, ControlStopped};
use uuid::Uuid;

use crate::models::Approval;
use crate::queries::control as queries;
use crate::queries::control::ApprovalCreate;

const HOUR: TimeDelta = TimeDelta::hours(1);
const DAY: TimeDelta = TimeDelta::days(1);

pub struct TurnControl {
    events: EventSink,
    bot_id: Uuid,
    request_id: Uuid,
    context: Dep<Context>,
}

impl TurnControl {
    pub fn new(events: EventSink, request: &On<BotTurnRequested>, context: Dep<Context>) -> Self {
        Self { events, bot_id: request.turn.bot_id, request_id: request.id(), context }
    }

    pub async fn authorize(
        &self,
        step: &str,
        tool: &str,
        arguments: &JsonObject,
        require_approval: bool,
    ) -> Result {
        let control = running(queries::find_control(self.db(), self.bot_id).await?)?;
        let lists = |tools: fn(&BotControl) -> &[String]| {
            control.as_ref().is_some_and(|control| tools(control).iter().any(|listed| listed == tool))
        };

        if lists(|control| &control.denied_tools) {
            return Err(ControlStopped::new("Tool access revoked").into());
        }

        let approval = match queries::find_step_approval(self.db(), self.request_id, step).await? {
            Some(approval) => approval,
            None if require_approval || lists(|control| &control.approval_tools) => {
                self.request_approval(step, tool, arguments).await?
            }
            None => return Ok(()),
        };

        match approval.approved {
            Some(true) if approval.covers(tool, arguments) => Ok(()),
            None if approval.covers(tool, arguments) => {
                Err(HookWaiting { topic: approval.id.to_string() }.into())
            }
            _ => Err(ControlStopped::new("Tool approval was denied, expired or no longer matches").into()),
        }
    }

    async fn request_approval(&self, step: &str, tool: &str, arguments: &JsonObject) -> Result<Approval> {
        let workflow_id =
            dbos::workflow_id().ok_or_else(|| ControlStopped::new("Approval requires a durable workflow"))?;
        let approval = ApprovalCreate {
            bot_id: self.bot_id,
            request_id: self.request_id,
            workflow_id: &workflow_id,
            step,
            tool,
            arguments: &serde_json::to_string(arguments)?,
            expires_at: utc_now() + DAY,
        };

        let approval = queries::create_approval(self.db(), approval).await?;
        let requested =
            ApprovalRequested { bot_id: self.bot_id, approval_id: approval.id, tool: tool.to_owned() };
        self.events.emit(requested.keyed(ApprovalRequested::key_for(approval.id))).await?;

        Ok(approval)
    }

    fn db(&self) -> &Db {
        self.events.db()
    }
}

#[async_trait]
impl Budget for TurnControl {
    async fn check(&self) -> Result {
        running(queries::find_control(self.db(), self.bot_id).await?).map(drop)
    }

    async fn reserve(&self) -> Result<Option<Uuid>> {
        queries::create_control(self.db(), self.bot_id).await?;

        let Some(control) = running(queries::find_control_for_update(self.db(), self.bot_id).await?)? else {
            return Ok(None);
        };
        let settings = &self.context.settings;
        let hourly_requests =
            control.hourly_requests.map_or(settings.default_hourly_requests.get().into(), i64::from);
        let daily_usd = control.daily_usd.unwrap_or(settings.default_daily_usd);
        let now = utc_now();

        queries::delete_charges(self.db(), self.bot_id, now - DAY).await?;

        for (period, requests, dollars) in [
            (HOUR, Some(hourly_requests), control.hourly_usd),
            (DAY, control.daily_requests.map(i64::from), Some(daily_usd)),
        ] {
            let used = queries::get_usage(self.db(), self.bot_id, now - period).await?;

            if requests.is_some_and(|limit| used.requests >= limit) {
                return Err(ControlStopped::new("The bot reached its model request limit").into());
            }

            if dollars.is_some_and(|limit| used.cost >= limit) {
                return Err(ControlStopped::new("The bot reached its spending limit").into());
            }
        }

        if let Some(limit) = settings.daily_usd
            && queries::get_total_cost(self.db(), now - DAY).await? >= limit
        {
            return Err(ControlStopped::new("All bots together reached the daily spending limit").into());
        }

        let charge_id = queries::create_charge(self.db(), self.bot_id, now).await?;
        self.db().commit().await?;
        Ok(Some(charge_id))
    }

    async fn settle(&self, charge_id: Uuid, cost: Option<Decimal>) -> Result {
        queries::update_charge_cost(self.db(), charge_id, cost).await?;
        self.db().commit().await?;

        let control = running(queries::find_control(self.db(), self.bot_id).await?)?;

        if cost.is_none() && control.is_some_and(|control| control.spending_limited()) {
            let reason = "The model has no known price, so the spending limit can't be applied";
            return Err(ControlStopped::new(reason).into());
        }

        Ok(())
    }
}

fn running(control: Option<BotControl>) -> Result<Option<BotControl>> {
    match control {
        Some(control) if control.paused => Err(ControlStopped::new("The bot is paused").into()),
        control => Ok(control),
    }
}
