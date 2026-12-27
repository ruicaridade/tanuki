use serde_json::json;
use tanuki::Result;
use tanuki::context::Context;
use tanuki::event::Occurrence;
use tanuki::events::{
    ApiMessageReceived, BotTaskRequested, BotTurnRequested, Conversational, MessageAudience,
    TeamMessageReceived,
};
use tanuki::models::Bot;
use tanuki::schema::turn::TurnInput;
use tanuki::scope::{Dep, Scope, Service};

use crate::prompts::PROMPTS;
use crate::queries::user as users;
use crate::services::TurnError;
use crate::services::message::MessageService;
use crate::services::task::TaskService;
use crate::services::team_thread::TeamThreadService;
use crate::services::turn_runner::works_on_files;

const PLUGIN_MISSING: &str = "the plugin that started this turn is gone";

#[derive(Service)]
pub struct TurnInputService {
    scope: Scope,
    context: Dep<Context>,
    tasks: Dep<TaskService>,
    threads: Dep<TeamThreadService>,
    messages: Dep<MessageService>,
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
                addressed: true,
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
            let (source, text) = match message.audience {
                MessageAudience::Private => (String::new(), message.text.clone()),
                MessageAudience::Shared => self.introduce_speaker(&message).await?,
            };
            let context = self.describe(request, origin, bot, &source).await?;
            return Ok(Some(TurnInput { addressed: true, ..TurnInput::new(context, text) }));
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
        let context = self.describe(request, &origin, bot, &turn.context).await?;
        Ok(Some(TurnInput { context, ..turn }))
    }

    async fn introduce_speaker(&self, message: &ApiMessageReceived) -> Result<(String, String)> {
        let speaker = users::find_user(self.scope.db(), message.user_id).await?.map(|user| user.email);
        let details = json!({ "speaker": speaker, "text": message.text });

        Ok((
            PROMPTS.render("shared_conversation.md.j2", json!({}))?,
            PROMPTS.render("shared_message.md.j2", details)?,
        ))
    }

    async fn describe(
        &self,
        request: &BotTurnRequested,
        origin: &Occurrence,
        bot: &Bot,
        source: &str,
    ) -> Result<String> {
        if request.isolated {
            let instruction = request.instruction.as_ref().filter(|instruction| !instruction.is_empty());
            return Ok(instruction.cloned().unwrap_or_else(|| source.to_owned()));
        }

        let speaks = self.messages.speaks(request).await?;
        let answered = self.messages.answered(&request.turn, origin).filter(|_| speaks);
        let abilities = match &answered {
            Some(here) => Some(self.messages.abilities(here, works_on_files(&self.context, bot)).await?),
            None => None,
        };

        PROMPTS.render(
            "turn_context.md.j2",
            json!({
                "source_context": source,
                "speaks": speaks,
                "abilities": abilities,
                "channel": answered.and_then(|answered| answered.address),
                "instruction": request.instruction,
                "hops": origin.envelope.hops,
                "hop_limit": self.context.settings.hop_limit,
            }),
        )
    }
}
