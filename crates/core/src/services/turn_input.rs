use serde_json::json;
use tanuki::Result;
use tanuki::context::Context;
use tanuki::event::Occurrence;
use tanuki::events::{
    ApiMessageReceived, BotTaskRequested, BotTurnRequested, Conversational, TeamMessageReceived, TurnDelivery,
};
use tanuki::models::Bot;
use tanuki::schema::turn::{SILENT_REPLY, TurnInput};
use tanuki::scope::{Dep, Scope, Service};

use crate::prompts::PROMPTS;
use crate::services::TurnError;
use crate::services::task::TaskService;
use crate::services::team_thread::TeamThreadService;

const PLUGIN_MISSING: &str = "the plugin that started this turn is gone";

#[derive(Service)]
pub struct TurnInputService {
    scope: Scope,
    context: Dep<Context>,
    tasks: Dep<TaskService>,
    threads: Dep<TeamThreadService>,
}

impl TurnInputService {
    pub async fn compose(
        &self,
        request: &BotTurnRequested,
        origin: &Occurrence,
        bot: &Bot,
    ) -> Result<Option<TurnInput>> {
        if let Some(message) = origin.on::<TeamMessageReceived>() {
            return self.threads.introduce(bot, &message).await;
        }

        let input = self.read(request, origin, bot).await?;

        let Some(input) = input else {
            return Ok(None);
        };

        if let Some(batch_id) = request.finished_batch_id {
            return Ok(Some(TurnInput {
                text: self.tasks.report(batch_id).await?,
                steerable: false,
                ..input
            }));
        }

        if let Some(message_id) = request.team_message_id {
            return Ok(Some(TurnInput {
                text: self.threads.read_aside(message_id).await?,
                steerable: true,
                ..input
            }));
        }

        Ok(Some(input))
    }

    async fn read(
        &self,
        request: &BotTurnRequested,
        origin: &Occurrence,
        bot: &Bot,
    ) -> Result<Option<TurnInput>> {
        if let Some(task) = origin.on::<BotTaskRequested>() {
            let context = self.tasks.introduce(bot, task.task_id).await?;
            return Ok(context.map(|context| TurnInput {
                steerable: false,
                ..TurnInput::new(context, task.text.clone())
            }));
        }

        if let Some(message) = origin.on::<ApiMessageReceived>() {
            return Ok(Some(TurnInput::new("", message.text.clone())));
        }

        let registry = &self.context.registry;
        let source = registry
            .owner(origin.name())
            .and_then(|owner| registry.turn_source(owner))
            .ok_or(TurnError::Incomplete { reason: PLUGIN_MISSING })?;
        let mut origin = origin.clone();

        if origin.is::<dyn Conversational>()
            && let Some(matched) = &origin.envelope.subscriptions
        {
            let Some(asked) = request.subscription_id.filter(|asked| matched.contains(asked)) else {
                return Ok(None);
            };
            origin.envelope.subscriptions = Some([asked].into());
        }

        let Some(turn) = source.compose_turn(&self.scope, &origin, bot).await? else {
            return Ok(None);
        };
        let context = self.describe(request, &origin, &turn)?;
        Ok(Some(TurnInput { context, ..turn }))
    }

    fn describe(&self, request: &BotTurnRequested, origin: &Occurrence, turn: &TurnInput) -> Result<String> {
        if request.isolated {
            let instruction = request.instruction.as_ref().filter(|instruction| !instruction.is_empty());
            return Ok(instruction.unwrap_or(&turn.context).clone());
        }

        PROMPTS.render(
            "turn_context.md.j2",
            json!({
                "source_context": turn.context,
                "deliver_reply": request.turn.delivery == TurnDelivery::Origin,
                "instruction": request.instruction,
                "hops": origin.envelope.hops,
                "hop_limit": self.context.settings.hop_limit,
                "silent_reply": SILENT_REPLY,
            }),
        )
    }
}
