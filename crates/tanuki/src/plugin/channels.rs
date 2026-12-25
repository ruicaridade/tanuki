use std::sync::Arc;

use async_trait::async_trait;

use crate::error::Result;
use crate::event::{Emit, Occurrence, On};
use crate::events::{BotMessageFailed, BotMessageRequested, HookFailed, MessageDestination};
use crate::hooks::{Hook, HookError};
use crate::models::Bot;
use crate::plugin::replies::REPORT_DELAY;
use crate::plugin::{ActionInfo, Plugin};
use crate::queries::connection as connections;
use crate::schema::JsonObject;
use crate::schema::channel::{ChannelAbilities, FileAbility};
use crate::schema::permission::ToolPermission;
use crate::scope::Scope;
use crate::services::{Deliveries, DeliveryCheck, MessageFiles};
use crate::turn::{ControlStopped, ToolRequirements};

pub struct FilePosting {
    pub permission: ToolPermission,
    pub ability: FileAbility,
}

pub struct Posting {
    pub permission: ToolPermission,
    pub max_characters: Option<usize>,
    pub files: Option<FilePosting>,
}

impl Posting {
    pub fn abilities(&self) -> ChannelAbilities {
        ChannelAbilities {
            max_characters: self.max_characters,
            files: self.files.as_ref().map(|files| files.ability),
        }
    }

    pub fn permissions(self) -> Vec<ToolPermission> {
        [self.permission].into_iter().chain(self.files.map(|files| files.permission)).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub target: String,
    pub label: String,
    pub conversation_key: String,
    pub memory_actor_id: String,
}

pub struct OpenedChannel {
    pub target: String,
    pub arguments: JsonObject,
    pub requirements: ToolRequirements,
}

#[async_trait]
pub trait Channels: ActionInfo {
    fn posting(&self) -> Posting;

    fn conversation_target(&self, event: &Occurrence) -> Option<String>;

    async fn list_channels(&self, _scope: &Scope, _bot: &Bot) -> Result<Vec<Channel>> {
        Ok(Vec::new())
    }

    async fn describe_channel(&self, _scope: &Scope, _bot: &Bot, _target: &str) -> Result<Option<Channel>> {
        Ok(None)
    }

    async fn open_channel(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        source: Option<&Occurrence>,
    ) -> Result<Option<OpenedChannel>>;

    async fn post(&self, scope: &Scope, message: &On<BotMessageRequested>, target: &str) -> Result;
}

pub async fn posting_check(
    scope: &Scope,
    bot: &Bot,
    plugin: &str,
    permission: ToolPermission,
    channel: OpenedChannel,
) -> Result<DeliveryCheck> {
    let connected = connections::find_bot_connection(scope.db(), bot.id, plugin).await?;

    Ok(DeliveryCheck {
        bot_id: bot.id,
        plugin: plugin.to_owned(),
        binding: connected.map(|connected| connected.version()),
        permission,
        arguments: channel.arguments,
        requirements: channel.requirements,
    })
}

pub async fn plan<T: Channels + Plugin>(
    plugin: &T,
    scope: &Scope,
    bot: &Bot,
    target: &str,
    text: &str,
    source: Option<&Occurrence>,
) -> Result<Option<Occurrence>> {
    let posting = plugin.posting();

    if posting.max_characters.is_some_and(|limit| text.chars().count() > limit) {
        return Ok(None);
    }

    let Some(mut channel) = plugin.open_channel(scope, bot, target, source).await? else {
        return Ok(None);
    };
    channel.arguments.insert("text".to_owned(), text.into());

    let target = channel.target.clone();
    let check = posting_check(scope, bot, plugin.name(), posting.permission, channel).await?;

    match scope.get::<dyn Deliveries>().await?.require(check).await {
        Err(error) if error.is::<ControlStopped>() => return Ok(None),
        checked => checked?,
    };

    let message = BotMessageRequested {
        bot_id: bot.id,
        destination: MessageDestination::Channel { plugin: plugin.name().to_owned(), target },
        text: text.to_owned(),
        files: Vec::new(),
        speaker_user_id: None,
        ends_turn: false,
    };
    Ok(Some(message.into_occurrence()))
}

pub fn hooks<T: Channels + Plugin>(owner: Arc<T>) -> Vec<Hook> {
    let name = owner.name().to_owned();
    let (host, posting_hook) = (name.clone(), format!("{name}.post_to_channel"));

    vec![
        Hook::on::<BotMessageRequested>(&name, "post_to_channel")
            .when(move |message| message.destination.is_channel_of(&host))
            .partition(|message| message.destination.partition(message.bot_id))
            .external_write()
            .silent_failure()
            .run(move |message, scope| {
                let owner = owner.clone();
                async move { post(&*owner, message, scope).await }
            }),
        Hook::on::<HookFailed>(&name, "record_lost_channel_message")
            .when(move |failure| failure.hook == posting_hook)
            .run(record_lost_message),
    ]
}

async fn post<T: Channels>(plugin: &T, message: On<BotMessageRequested>, scope: Scope) -> Result {
    let MessageDestination::Channel { target, .. } = &message.destination else {
        return Ok(());
    };

    plugin.post(&scope, &message, target).await?;
    forget_files(&message, &scope).await
}

pub(crate) async fn forget_files(message: &BotMessageRequested, scope: &Scope) -> Result {
    if message.files.is_empty() {
        return Ok(());
    }

    scope.get::<dyn MessageFiles>().await?.delete(&message.files).await
}

async fn record_lost_message(failure: On<HookFailed>, scope: Scope) -> Result {
    let lost = scope.events().get_as::<BotMessageRequested>(failure.event_id).await?;
    let lost = lost.ok_or(HookError::ReplyOrigin(failure.event_id))?;
    let MessageDestination::Channel { plugin, target } = &lost.destination else {
        return Ok(());
    };

    let failed = BotMessageFailed {
        bot_id: lost.bot_id,
        message_id: lost.id(),
        plugin: plugin.clone(),
        target: target.clone(),
        uncertain: failure.operation_id.is_some(),
    };
    scope.events().emit_after(REPORT_DELAY, failed).await?;
    Ok(())
}
