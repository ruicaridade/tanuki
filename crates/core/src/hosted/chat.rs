use std::collections::{BTreeMap, HashMap};

use serde_json::to_value;
use tanuki::axum::extract::Request;
use tanuki::prelude::*;
use tanuki::protocol::{
    ChannelRequest, ChannelsAnswer, ComposeAnswer, ComposeRequest, EventQuestion, HookAnswer,
    InitiatorAnswer, OpenAnswer, PluginChannel, PostRequest, RelatedAnswer, ReplyAnswer, ReplyRequest,
    ReplyStep, SubscriptionAnswer, SubscriptionCheck,
};
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::permission::{ArgumentRule, EnforcedValue};
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;
use tanuki::schema::{JsonObject, parse};
use tanuki::turn::{SubscriptionRule, ToolRequirements};

use crate::hosted::access::Grant;
use crate::hosted::events::{About, HostedEvent, describe};
use crate::hosted::hooks::operation_id;
use crate::hosted::host::{HostError, QUESTION_LIMIT, WORK_LIMIT};
use crate::hosted::plugin::HostedPlugin;
use crate::services::subscription_matcher::list_matching;

const POST: &str = "post_to_channel";

#[schema]
#[derive(Default)]
struct Requirements {
    #[serde(default)]
    #[garde(dive)]
    constraints: Vec<ArgumentRule>,
    #[serde(default)]
    enforced: BTreeMap<String, EnforcedValue>,
    #[serde(default)]
    subscription: Option<SubscriptionRequirement>,
}

#[schema]
struct SubscriptionRequirement {
    event_type: String,
    group: String,
    target: String,
}

struct HostedReplies {
    plugin: HostedPlugin,
    scope: Scope,
}

impl HostedPlugin {
    fn about(&self, event: &Occurrence) -> Grant {
        Grant { cause: Some(event.id()), ..Grant::default() }
    }

    fn question(&self, event: &Occurrence, bot: Option<&Bot>) -> Result<EventQuestion> {
        Ok(EventQuestion {
            event: describe(event)?,
            bot: bot.map(|bot| self.describe_bot(bot)),
            core: self.program.core(QUESTION_LIMIT, self.about(event))?,
        })
    }

    async fn ask_channels(
        &self,
        scope: &Scope,
        path: &str,
        bot: &Bot,
        target: Option<&str>,
    ) -> Result<Vec<Channel>> {
        let request = self.channel_request(bot, target, None)?;
        scope.db().release().await?;

        let answer: ChannelsAnswer =
            self.program.ask(path, &request, QUESTION_LIMIT).await?.unwrap_or_default();
        Ok(answer.channels.into_iter().map(read_channel).collect())
    }

    fn channel_request(
        &self,
        bot: &Bot,
        target: Option<&str>,
        source: Option<&Occurrence>,
    ) -> Result<ChannelRequest> {
        let cause = source.map(|source| self.about(source)).unwrap_or_default();

        Ok(ChannelRequest {
            bot: self.describe_bot(bot),
            target: target.map(str::to_owned),
            source: source.map(|source| self.describe_seen(source)).transpose()?,
            core: self.program.core(QUESTION_LIMIT, cause)?,
        })
    }
}

#[async_trait]
impl EventSource for HostedPlugin {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        self.receive_webhook(scope, request).await
    }
}

#[async_trait]
impl TurnSource for HostedPlugin {
    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        let mut event = event.clone();

        if event.envelope.subscriptions.is_none()
            && let Some(conversational) = event.on::<dyn Conversational>()
        {
            let matched = list_matching(scope.db(), &conversational).await?;
            let matched = matched.into_iter().filter(|subscription| subscription.bot_id == bot.id);
            event.envelope.subscriptions = Some(matched.map(|subscription| subscription.id).collect());
        }

        let request = ComposeRequest {
            event: describe(&event)?,
            bot: self.describe_bot(bot),
            core: self.program.core(QUESTION_LIMIT, self.about(&event))?,
        };
        scope.db().release().await?;

        let ComposeAnswer { input } = self.program.require("compose", &request, QUESTION_LIMIT).await?;
        Ok(input.map(|input| TurnInput {
            steerable: input.steerable,
            addressed: input.addressed,
            ..TurnInput::new(input.context, input.text)
        }))
    }

    async fn initiator(&self, scope: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let question = self.question(event, None)?;
        scope.db().release().await?;

        let answer: InitiatorAnswer =
            self.program.ask("initiator", &question, QUESTION_LIMIT).await?.unwrap_or_default();

        if !answer.known {
            return Ok(None);
        }

        let identity = match answer.identity {
            Some(identity) => Some(parse::<VerifiedIdentity>(to_value(VerifiedIdentity {
                plugin: self.label().parse().map_err(|_| self.unreadable())?,
                external_id: identity.external_id.parse().map_err(|_| self.unreadable())?,
                email: identity.email.parse().map_err(|_| self.unreadable())?,
            })?)?),
            None => None,
        };
        Ok(Some(TurnInitiator { user_id: answer.user_id, identity }))
    }
}

#[async_trait]
impl Observer for HostedPlugin {
    fn offers_signal(&self, event_type: &str) -> bool {
        self.definition.kind(event_type).is_some_and(|declared| {
            declared.signal && declared.needs.as_ref().is_none_or(|needed| self.program.is_set(needed))
        })
    }

    fn supports_external_delivery(&self) -> bool {
        self.definition.manifest.external_delivery
    }

    async fn related_event(
        &self,
        scope: &Scope,
        event: &Occurrence,
        bot: &Bot,
    ) -> Result<Option<Occurrence>> {
        if !self.definition.manifest.related_events {
            return Ok(None);
        }

        let question = self.question(event, Some(bot))?;
        scope.db().release().await?;

        let RelatedAnswer { event_id } = self.program.require("related", &question, QUESTION_LIMIT).await?;
        let Some(event_id) = event_id else {
            return Ok(None);
        };

        let related = scope.events().get(event_id).await?;
        Ok(related.filter(|related| self.owns(related)))
    }

    async fn refuses(&self, scope: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        if !self.definition.manifest.subscription_check {
            return Ok(None);
        }

        let check = SubscriptionCheck {
            bot: self.describe_bot(bot),
            subscription: serde_json::from_value(to_value(draft)?)?,
            core: self.program.core(QUESTION_LIMIT, Grant::default())?,
        };
        scope.db().release().await?;

        let SubscriptionAnswer { refused } =
            self.program.require("subscription", &check, QUESTION_LIMIT).await?;
        Ok(refused)
    }
}

#[async_trait]
impl ReplyChannel for HostedPlugin {
    type Origin = HostedEvent;

    fn reply_receipt(&self) -> Option<&'static Kind> {
        let receipt = self.definition.chat()?.receipt.as_deref()?;
        self.definition.kind(receipt).map(|declared| declared.kind)
    }

    fn answers_kind(&self, kind: &Kind) -> bool {
        self.definition.chat().is_some_and(|chat| chat.origin == kind.name)
    }

    async fn replies(&self, scope: &Scope) -> Result<Dep<dyn Replies<HostedEvent>>> {
        Ok(Dep::new(Arc::new(HostedReplies { plugin: self.clone(), scope: scope.clone() })))
    }
}

impl HostedReplies {
    async fn take(
        &self,
        step: ReplyStep,
        event: &Occurrence,
        origin: &Occurrence,
        files: Vec<Uuid>,
    ) -> Result<ReplyAnswer> {
        let plugin = &self.plugin;
        let context: HookContext = self.scope.build().await?;
        let hook = format!("{}.{}", plugin.label(), hook_of(step));
        let request = ReplyRequest {
            step,
            event: describe(event)?,
            origin: describe(origin)?,
            operation_id: operation_id(event.id(), &hook),
            final_attempt: context.final_attempt,
            core: plugin.program.core(WORK_LIMIT, Grant { files, ..plugin.about(event) })?,
        };
        self.scope.db().release().await?;

        let mut answer: ReplyAnswer = plugin.program.require("reply", &request, WORK_LIMIT).await?;
        let about = About { bot_id: event.acting_bot(), ..About::default() };
        plugin.record(self.scope.events(), std::mem::take(&mut answer.events), about).await?;
        Ok(answer)
    }
}

#[async_trait]
impl Replies<HostedEvent> for HostedReplies {
    async fn post_message(&self, message: &On<BotMessageRequested>, origin: &On<HostedEvent>) -> Result {
        let files = message.files.iter().map(|file| file.id).collect();
        self.take(ReplyStep::PostMessage, message.occurrence(), origin.occurrence(), files).await.map(drop)
    }

    async fn end_turn(&self, turn: &On<BotTurnCompleted>, origin: &On<HostedEvent>) -> Result {
        self.take(ReplyStep::EndTurn, turn.occurrence(), origin.occurrence(), Vec::new()).await.map(drop)
    }

    async fn post_notice(&self, notice: &On<BotNoticeRequested>, origin: &On<HostedEvent>) -> Result {
        self.take(ReplyStep::PostNotice, notice.occurrence(), origin.occurrence(), Vec::new()).await.map(drop)
    }

    async fn mark_hop_limit(&self, turn: &On<BotTurnSkipped>, origin: &On<HostedEvent>) -> Result {
        self.take(ReplyStep::MarkHopLimit, turn.occurrence(), origin.occurrence(), Vec::new()).await.map(drop)
    }

    async fn refuse_access(&self, turn: &On<BotTurnSkipped>, origin: &On<HostedEvent>) -> Result<bool> {
        let answer =
            self.take(ReplyStep::RefuseAccess, turn.occurrence(), origin.occurrence(), Vec::new()).await?;
        Ok(answer.told)
    }
}

#[async_trait]
impl Channels for HostedPlugin {
    fn posting(&self) -> Posting {
        let channels = self.definition.channels().expect("only a plugin with channels takes this role");
        let files = channels.files.as_ref();

        Posting {
            permission: channels.permission.clone(),
            max_characters: channels.max_characters,
            files: files
                .map(|files| FilePosting { permission: files.permission.clone(), ability: files.ability }),
        }
    }

    fn conversation_target(&self, event: &Occurrence) -> Option<String> {
        event.on::<HostedEvent>()?.conversation()?.target.clone()
    }

    async fn list_channels(&self, scope: &Scope, bot: &Bot) -> Result<Vec<Channel>> {
        self.ask_channels(scope, "channels/list", bot, None).await
    }

    async fn describe_channel(&self, scope: &Scope, bot: &Bot, target: &str) -> Result<Option<Channel>> {
        Ok(self.ask_channels(scope, "channels/describe", bot, Some(target)).await?.pop())
    }

    async fn open_channel(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        source: Option<&Occurrence>,
    ) -> Result<Option<OpenedChannel>> {
        let request = self.channel_request(bot, Some(target), source)?;
        scope.db().release().await?;

        let answer: OpenAnswer =
            self.program.ask("channels/open", &request, QUESTION_LIMIT).await?.unwrap_or_default();
        let Some(channel) = answer.channel else {
            return Ok(None);
        };

        Ok(Some(OpenedChannel {
            target: channel.target,
            arguments: channel.arguments,
            requirements: self.read_requirements(channel.requirements)?,
        }))
    }

    async fn post(&self, scope: &Scope, message: &On<BotMessageRequested>, target: &str) -> Result {
        let context: HookContext = scope.build().await?;
        let event = message.occurrence();
        let files = message.files.iter().map(|file| file.id).collect();
        let request = PostRequest {
            target: target.to_owned(),
            message: describe(event)?,
            operation_id: operation_id(event.id(), &format!("{}.{POST}", self.label())),
            final_attempt: context.final_attempt,
            core: self.program.core(WORK_LIMIT, Grant { files, ..self.about(event) })?,
        };
        scope.db().release().await?;

        let HookAnswer { events } = self.program.require("channels/post", &request, WORK_LIMIT).await?;
        let about = About { bot_id: Some(message.bot_id), ..About::default() };
        self.record(scope.events(), events, about).await
    }
}

impl HostedPlugin {
    pub fn unreadable(&self) -> HostError {
        HostError::Unreadable { plugin: self.label().to_owned() }
    }

    fn read_requirements(&self, given: JsonObject) -> Result<ToolRequirements> {
        let read: Requirements = parse(given.into()).map_err(|_| self.unreadable())?;
        let subscription = read.subscription.map(|rule| SubscriptionRule {
            event_type: rule.event_type,
            group: rule.group,
            target: rule.target,
        });

        Ok(ToolRequirements {
            constraints: read.constraints,
            enforced: HashMap::from_iter(read.enforced),
            subscription,
            ..ToolRequirements::default()
        })
    }
}

fn hook_of(step: ReplyStep) -> &'static str {
    match step {
        ReplyStep::PostMessage => "post_message",
        ReplyStep::EndTurn => "end_turn",
        ReplyStep::PostNotice => "post_notice",
        ReplyStep::MarkHopLimit => "mark_hop_limit",
        ReplyStep::RefuseAccess => "refuse_access",
    }
}

fn read_channel(channel: PluginChannel) -> Channel {
    Channel {
        target: channel.target,
        label: channel.label,
        conversation_key: channel.conversation_key,
        memory_actor_id: channel.memory_actor_id,
    }
}
