use std::sync::Arc;

use sha2::{Digest, Sha256};
use tanuki::Result;
use tanuki::checkpoints::Journal;
use tanuki::context::Context;
use tanuki::event::{EventSink, Occurrence, On};
use tanuki::events::{
    ApiMessageReceived, BotTaskRequested, BotTurnRequested, TeamMessageReceived, Turn, TurnSkipReason,
};
use tanuki::models::Bot;
use tanuki::protocol::runtime::FILE_TOOLS;
use tanuki::schema::bot::BotBuiltinTool;
use tanuki::schema::turn::TurnReply;
use tanuki::scope::{Dep, Service};
use tanuki::services::{Bots, Subscriptions};
use tanuki::tool::{Participants, ToolContext};
use tanuki::turn::{Budget, ControlStopped, TurnWorkspace};

use crate::mcp::ToolLimit;
use crate::policy::TurnControl;
use crate::queries::event as records;
use crate::services::task::TaskService;
use crate::services::{
    BotTurnService, RunningTurn, TurnError, TurnInputService, TurnRequest, TurnSteeringService,
    VisibilityService,
};
use crate::telemetry::API;
use crate::turns::Addressed;

const WAITING_LIMIT: i64 = 100;
const SESSION_DIGEST: usize = 24;
const EMPTY_REPLY: &str = "the bot returned an empty reply";
const ORIGIN_MISSING: &str = "the event that started this turn is gone";

#[derive(Service)]
pub struct TurnRunner {
    events: EventSink,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    subscriptions: Dep<dyn Subscriptions>,
    turns: Dep<BotTurnService>,
    inputs: Dep<TurnInputService>,
    steering: Dep<TurnSteeringService>,
    visibility: Dep<VisibilityService>,
    tasks: Dep<TaskService>,
}

impl TurnRunner {
    pub async fn run(&self, request: &On<BotTurnRequested>, journal: &Arc<Journal>) -> Result {
        let Some(bot) = self.bots.find(request.turn.bot_id).await? else {
            return self.skip(request, TurnSkipReason::BotMissing).await;
        };
        let Some(origin) = self.events.get(request.turn.origin_event_id).await? else {
            self.events.emit(request.failed(ORIGIN_MISSING, request.turn.initiator_user_id, None)).await?;
            return Ok(());
        };

        if origin.envelope.hops >= self.context.settings.hop_limit {
            return self.skip(request, TurnSkipReason::HopLimit).await;
        }

        if records::count_waiting_turns(self.events.db(), request.id(), &request.actor_id).await?
            >= WAITING_LIMIT
        {
            return self.skip(request, TurnSkipReason::TooManyWaiting).await;
        }

        let Some(input) = self.inputs.compose(request, &origin, &bot).await? else {
            return self.skip(request, TurnSkipReason::AccessDenied).await;
        };

        let limit = self.tasks.limit(&bot, request).await?;
        let bot = Arc::new(if matches!(limit, Some(ToolLimit::Task { .. })) { alone(bot) } else { bot });
        let tools = self.open_context(request, &origin, bot.clone()).await?;
        let control = Arc::new(TurnControl::new(self.events.clone(), request, self.context.clone()));
        let addressed = Addressed::new(input.addressed);
        let turn = TurnRequest {
            context: tools.clone(),
            input,
            limit,
            journal: journal.clone(),
            control: control.clone(),
            addressed: addressed.clone(),
        };
        let running = RunningTurn {
            request: request.clone(),
            origin: origin.clone(),
            bot,
            participants: tools.participants.clone(),
            addressed,
        };

        let error = match self.answer(turn, running).await {
            Ok(reply) if !reply.delivered && reply.text.trim().is_empty() => {
                return Err(TurnError::Incomplete { reason: EMPTY_REPLY }.into());
            }
            Ok(reply) => {
                let hops = origin.envelope.hops + u32::from(origin.kind().counts_as_hop);
                self.events.emit(request.completed(reply, tools.speaker_user_id(), hops)).await?;
                return Ok(());
            }
            Err(error) => error,
        };

        if matches!(control.is_stopped().await, Ok(true)) {
            return Ok(());
        }

        let usage = match error.find::<TurnError>() {
            Some(TurnError::StructuredOutput { usage }) => Some(*usage),
            _ if error.is::<ControlStopped>() => None,
            _ => return Err(error),
        };
        self.events.emit(request.failed(error.to_string(), tools.speaker_user_id(), usage)).await?;
        Ok(())
    }

    async fn answer(&self, turn: TurnRequest, running: RunningTurn) -> Result<TurnReply> {
        let control = turn.control.clone();
        control.check().await?;

        let reply = if running.request.isolated {
            self.turns.take_isolated_turn(turn).await?
        } else {
            self.turns.take_turn(turn, self.steering.follow(running)).await?
        };

        control.hold().await?;
        Ok(reply)
    }

    async fn open_context(
        &self,
        request: &On<BotTurnRequested>,
        origin: &Occurrence,
        bot: Arc<Bot>,
    ) -> Result<ToolContext> {
        let initiator = request.turn.initiator_user_id;
        let conversation_key = &request.turn.conversation_key;
        let memory_actor_id =
            self.visibility.current_actor(conversation_key, &request.memory_actor_id).await?;
        let participants = Participants::new(initiator);
        participants.join(self.tasks.participants(request).await?);

        Ok(ToolContext {
            session_id: session_id(&request.turn),
            actor_id: request.actor_id.clone(),
            memory_actor_id,
            initiator_user_id: initiator,
            participants,
            origin: Some(origin.clone()).filter(comes_from_outside),
            origin_plugin: request.turn.origin_plugin.clone(),
            connected: Arc::new(self.subscriptions.connected_plugins(&bot).await?),
            events: self.events.clone(),
            workspace: (works_on_files(&self.context, &bot) && !request.isolated)
                .then(|| Arc::new(TurnWorkspace::default())),
            operation_id: None,
            workflow_id: dbos::workflow_id(),
            bot,
        })
    }

    async fn skip(&self, request: &On<BotTurnRequested>, reason: TurnSkipReason) -> Result {
        self.events.emit(request.skipped(reason)).await?;
        Ok(())
    }
}

pub fn works_on_files(context: &Context, bot: &Bot) -> bool {
    context.registry.computers().is_some()
        && bot.config.builtin_tools.iter().any(|tool| FILE_TOOLS.contains(&(*tool).into()))
}

fn comes_from_outside(origin: &Occurrence) -> bool {
    !origin.is::<ApiMessageReceived>()
        && !origin.is::<BotTaskRequested>()
        && !origin.is::<TeamMessageReceived>()
}

fn alone(mut bot: Bot) -> Bot {
    bot.config.builtin_tools.retain(|tool| *tool != BotBuiltinTool::Subagent);
    bot
}

pub fn session_id(turn: &Turn) -> String {
    let source = turn.origin_plugin.as_deref().unwrap_or(API);
    let digest = hex::encode(Sha256::digest(&turn.conversation_key));
    format!("{source}-{}-{}", turn.bot_id.simple(), &digest[..SESSION_DIGEST])
}
