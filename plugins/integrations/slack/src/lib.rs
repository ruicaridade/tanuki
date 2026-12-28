mod api;
mod apps;
mod avatar;
mod channels;
mod conversations;
mod defaults;
mod desk;
mod errors;
mod events;
mod files;
mod hooks;
mod installations;
mod intake;
mod manifest;
mod members;
mod messenger;
mod models;
mod queries;
mod reception;
mod replies;
mod routes;
mod schema;
mod socket;
#[cfg(test)]
mod socket_tests;
#[cfg(test)]
mod tests;
mod text;
mod tools;
mod transfers;
mod turns;
mod wire;
mod workspaces;

use std::sync::Arc;

use serde_json::json;
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    ChannelRequest, ChannelsAnswer, ComposeRequest, ComposedTurn, EventQuestion, HookCall, InitiatorAnswer,
    PluginContext, PluginConversation, PluginEvent, PluginOpenedChannel, PostRequest, ReplyAnswer,
    ReplyRequest, SubscriptionCheck, TurnOffer, WebAnswer, WebRequest,
};
use tanuki_plugin::{
    Core, Listener, Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, database, render,
};
use tracing::warn;

use crate::api::SlackApi;
use crate::channels::{ChannelDirectory, Target};
use crate::conversations::Conversations;
use crate::desk::{Desk, Signals};
use crate::errors::SlackError;
use crate::events::{Event, SlackMessageReceived};
use crate::hooks::Hooks;
use crate::messenger::Messenger;
use crate::reception::Reception;
use crate::replies::Replies;
use crate::routes::Routes;
use crate::tools::{CONNECT_SLACK_APP, PREVIEW_AVATAR, SlackAppTool};
use crate::transfers::{Transfers, Unsaved, WRITE_FAILED};
use crate::turns::MessageRequested;

const NAME: &str = "slack";
const ATTACHMENTS: &str = include_str!("../prompts/attachments.md.j2");
const LOST_CHANNEL: &str = "the message names no Slack channel";
const NO_WORKSPACE: &str = "you have no workspace to save files in";

pub struct Slack {
    api: Arc<SlackApi>,
    db: PgPool,
    signals: Arc<Signals>,
}

impl Slack {
    pub fn connect() -> Result<Self> {
        Ok(Self { api: Arc::new(SlackApi::connect()?), db: database()?, signals: Arc::default() })
    }

    fn desk(&self, core: impl Into<Core>) -> Desk {
        Desk::new(self.api.clone(), self.db.clone(), core.into(), self.signals.clone())
    }
}

#[async_trait]
impl Plugin for Slack {
    fn tools(&self) -> Vec<Tool> {
        tools::declared()
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        let desk = self.desk(Core::of(&call.context)?);
        Ok(SlackAppTool { desk: &desk }.call(&call).await?)
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let Some(message) = context.origin.as_ref().and_then(SlackMessageReceived::read) else {
            return Ok(TurnOffer { tools: Some(vec![CONNECT_SLACK_APP.to_owned()]), ..TurnOffer::default() });
        };

        let unsaved = if context.workspace {
            let desk = self.desk(Core::of(&context)?);
            Transfers { desk: &desk }.save(context.bot.id, &message).await.unwrap_or_else(|error| {
                warn!(%error, "slack attachments not saved");
                all_unsaved(&message, WRITE_FAILED)
            })
        } else {
            all_unsaved(&message, NO_WORKSPACE)
        };

        Ok(TurnOffer {
            instructions: describe_unsaved(&unsaved)?,
            tools: Some(vec![CONNECT_SLACK_APP.to_owned(), PREVIEW_AVATAR.to_owned()]),
            ..TurnOffer::default()
        })
    }

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        let desk = self.desk(call.core.clone());
        Ok(Hooks { desk: &desk }.run(&call).await?)
    }

    async fn listen(&self, listener: Listener) -> Result {
        let (api, db, signals) = (self.api.clone(), self.db.clone(), self.signals.clone());
        Reception { api, db, signals, listener }.run().await
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        let desk = self.desk(request.core.clone());
        let answered = Routes { desk: &desk }.request(&request).await;
        Ok(answered.unwrap_or_else(|failure| routes::refuse(&failure)))
    }

    async fn compose(&self, request: ComposeRequest) -> Result<Option<ComposedTurn>> {
        let message = SlackMessageReceived::read(&request.event).ok_or(SlackError::Event)?;
        let desk = self.desk(request.core);
        Ok(Conversations { desk: &desk }.compose(&message, request.bot.id).await.map(Some)?)
    }

    async fn initiator(&self, question: EventQuestion) -> Result<InitiatorAnswer> {
        let Some(message) = SlackMessageReceived::read(&question.event) else {
            return Ok(InitiatorAnswer::default());
        };

        let desk = self.desk(question.core);
        Ok(Conversations { desk: &desk }.find_initiator(&message).await?)
    }

    async fn conversation(&self, question: EventQuestion) -> Result<Option<PluginConversation>> {
        Ok(SlackMessageReceived::read(&question.event).map(|message| message.conversation()))
    }

    async fn refuses(&self, check: SubscriptionCheck) -> Result<Option<String>> {
        let filter = check.subscription.get("filter").cloned().unwrap_or_else(|| json!({}));
        let desk = self.desk(check.core);
        Ok(Conversations { desk: &desk }.refuses(check.bot.id, &filter).await?)
    }

    async fn reply(&self, request: ReplyRequest) -> Result<ReplyAnswer> {
        let desk = self.desk(request.core.clone());
        Ok(Replies { desk: &desk }.answer(&request).await?)
    }

    async fn list_channels(&self, request: ChannelRequest) -> Result<ChannelsAnswer> {
        let desk = self.desk(request.core);
        let channels = ChannelDirectory { desk: &desk }.list(request.bot.id).await?;
        Ok(ChannelsAnswer { channels })
    }

    async fn describe_channel(&self, request: ChannelRequest) -> Result<ChannelsAnswer> {
        let Some(target) = request.target.as_deref().and_then(|target| Target::read(target, None)) else {
            return Ok(ChannelsAnswer::default());
        };

        let desk = self.desk(request.core);
        let found = ChannelDirectory { desk: &desk }.describe(request.bot.id, target).await?;
        Ok(ChannelsAnswer { channels: found.into_iter().collect() })
    }

    async fn open_channel(&self, request: ChannelRequest) -> Result<Option<PluginOpenedChannel>> {
        let source = request.source.as_ref().and_then(SlackMessageReceived::read);
        let target = request.target.as_deref().and_then(|target| Target::read(target, source.as_ref()));

        let Some(target) = target else {
            return Ok(None);
        };

        let desk = self.desk(request.core);
        Ok(ChannelDirectory { desk: &desk }.open(request.bot.id, &target).await.map(Some)?)
    }

    async fn post(&self, request: PostRequest) -> Result<Vec<PluginEvent>> {
        let target = Target::read(&request.target, None);
        let target = target.ok_or(SlackError::Target { reason: LOST_CHANNEL })?;
        let message: MessageRequested =
            serde_json::from_value(request.message.data.into()).map_err(Refusal::refused)?;

        let desk = self.desk(request.core);
        let place = target.place(message.bot_id);
        Ok(Messenger { desk: &desk }.post_bot_message(place, &message, None).await?)
    }
}

fn all_unsaved(message: &SlackMessageReceived, reason: &str) -> Vec<Unsaved> {
    let pending = files::pending(&message.files);
    pending.map(|(number, _)| Unsaved { number, reason: reason.to_owned() }).collect()
}

fn describe_unsaved(unsaved: &[Unsaved]) -> Result<Option<String>> {
    if unsaved.is_empty() {
        return Ok(None);
    }

    render(ATTACHMENTS, json!({ "unsaved": unsaved })).map(Some)
}
