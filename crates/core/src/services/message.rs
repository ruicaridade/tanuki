use std::path::Path;

use serde_json::Value;
use tanuki::context::Context;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::plugin::channels::posting_check;
use tanuki::plugin::{Channels, OpenedChannel, Posting};
use tanuki::prelude::*;
use tanuki::schema::channel::{ChannelAbilities, ChannelAddress, ChannelListItem, address};
use tanuki::schema::permission::ToolPermission;
use tanuki::services::{DeliveryCheck, WorkspaceError};
use tanuki::text;
use tanuki::turn::ToolRequirements;

use crate::policy::{ToolUse, Verdict};
use crate::queries::event::count_other_causes;
use crate::queries::message_file as files;
use crate::services::VisibilityService;

pub const SEND_MESSAGE: &str = "send_message";

const HERE: &str = "the conversation you're answering";
const TURN_OVER: &str = "Your turn is over. Write nothing more.";
const LISTED_CHANNELS: usize = 50;

text!(pub MessageText(1..=100000, trim));
text!(pub FilePath(1..=1000));

#[derive(Debug, thiserror::Error, Failure)]
pub enum MessageError {
    #[error("Nothing was sent. A message needs text, files or both")]
    Empty,
    #[error(
        "Nothing was sent. This turn has no conversation to answer, so set channel to an address from \
        list_channels"
    )]
    ChannelRequired,
    #[error(
        "Nothing was sent. {channel:?} is no channel you can use. Copy an address from list_channels{hint}"
    )]
    UnknownChannel { channel: String, hint: String },
    #[error(
        "Nothing was sent. The text has {length} characters and {place} takes {limit}. Shorten or split it"
    )]
    TooLong { length: usize, limit: usize, place: String },
    #[error("Nothing was sent. {place} can't take files, only text")]
    TextOnly { place: String },
    #[error("Nothing was sent. {place} takes {limit} files in a message")]
    TooManyFiles { limit: usize, place: String },
}

#[schema]
pub struct MessageCreate {
    #[serde(default)]
    #[schemars(description = "What people will read")]
    pub text: Option<MessageText>,
    #[serde(default)]
    #[garde(length(max = 10))]
    #[schemars(description = "Paths of files in your workspace to attach")]
    pub files: Vec<FilePath>,
    #[serde(default)]
    #[schemars(
        description = "Leave it out to write in the conversation you're answering. To write somewhere else, \
        copy the address from list_channels"
    )]
    pub channel: Option<ChannelAddress>,
    #[serde(default)]
    #[schemars(description = "Set it to true on your last message to end your turn with it")]
    pub end_turn: bool,
}

#[schema]
pub struct SentMessage {
    #[schemars(description = "Where the message went")]
    pub sent_to: String,
    pub next: Option<String>,
}

pub struct AnsweredConversation {
    pub turn: Turn,
    pub hops: u32,
    pub address: Option<String>,
    posting: Option<(String, Posting)>,
}

impl AnsweredConversation {
    pub fn abilities(&self) -> ChannelAbilities {
        self.posting.as_ref().map(|(_, posting)| posting.abilities()).unwrap_or_default()
    }
}

struct Route {
    destination: MessageDestination,
    place: String,
    abilities: ChannelAbilities,
    checks: Vec<DeliveryCheck>,
}

#[derive(Service)]
pub struct MessageService {
    scope: Scope,
    context: Dep<Context>,
    visibility: Dep<VisibilityService>,
}

impl MessageService {
    pub async fn is_offered(&self, context: &ToolContext) -> Result<bool> {
        match context.request() {
            Some(request) => self.speaks(&request).await,
            None => Ok(true),
        }
    }

    pub async fn speaks(&self, request: &BotTurnRequested) -> Result<bool> {
        let turn = &request.turn;
        let registry = &self.context.registry;

        if request.isolated || turn.task_id.is_some()
            || request.answers_in_thread() || registry.is_internal(turn.origin_plugin.as_deref()) {
            return Ok(false);
        }

        for plugin in registry.plugins() {
            if plugin.reads_answer(&self.scope, request).await? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    pub fn answered(&self, turn: &Turn, origin: &Occurrence) -> Option<AnsweredConversation> {
        if turn.delivery != TurnDelivery::Origin {
            return None;
        }

        let host = turn.origin_plugin.as_deref();
        let channels = host.and_then(|host| Some((host, self.channels_of(host)?)));
        let target =
            channels.and_then(|(host, channels)| Some(address(host, &channels.conversation_target(origin)?)));

        Some(AnsweredConversation {
            turn: turn.clone(),
            hops: origin.envelope.hops + u32::from(origin.kind().counts_as_hop),
            address: target,
            posting: channels.map(|(host, channels)| (host.to_owned(), channels.posting())),
        })
    }

    pub async fn check(&self, context: &ToolContext, draft: &MessageCreate) -> Result<Vec<DeliveryCheck>> {
        Ok(self.route(context, draft).await?.checks)
    }

    pub async fn send(&self, context: &ToolContext, draft: MessageCreate) -> Result<SentMessage> {
        let route = self.route(context, &draft).await?;
        let files = self.keep_files(context, &draft.files, route.abilities).await?;
        let message = BotMessageRequested {
            bot_id: context.bot.id,
            destination: route.destination,
            text: draft.text.map(String::from).unwrap_or_default(),
            files,
            speaker_user_id: context.speaker_user_id(),
            ends_turn: draft.end_turn,
        };
        let hops = self.count_hops(context).await?;
        context.events.emit(message.draft().hops(hops)).await?;

        Ok(SentMessage { sent_to: route.place, next: draft.end_turn.then(|| TURN_OVER.to_owned()) })
    }

    pub async fn list_channels(&self, context: &ToolContext) -> Result<Vec<ChannelListItem>> {
        let here = self.conversation(context).await?;
        let current = here.as_ref().and_then(|here| here.address.clone());
        let mut found = Vec::new();

        if let (Some(here), Some(channel)) = (&here, &current) {
            found.push(ChannelListItem {
                channel: channel.clone(),
                label: HERE.to_owned(),
                current: true,
                abilities: here.abilities(),
            });
        }

        for plugin in self.context.registry.plugins() {
            let Some(channels) = plugin.channels() else {
                continue;
            };

            for channel in channels.list_channels(&self.scope, &context.bot).await? {
                let channel_address = address(plugin.name(), &channel.target);

                if current.as_ref() == Some(&channel_address)
                    || !self.may_know(context, &channel.conversation_key, &channel.memory_actor_id).await?
                    || !self.may_post(context, plugin.name(), channels, &channel.target).await?
                {
                    continue;
                }

                found.push(ChannelListItem {
                    channel: channel_address,
                    label: channel.label,
                    current: false,
                    abilities: channels.posting().abilities(),
                });

                if found.len() >= LISTED_CHANNELS {
                    return Ok(found);
                }
            }
        }

        Ok(found)
    }

    pub async fn list_sent(&self, request_id: Uuid) -> Result<Vec<On<BotMessageRequested>>> {
        self.scope.events().list_caused(request_id).await
    }

    async fn conversation(&self, context: &ToolContext) -> Result<Option<AnsweredConversation>> {
        let Some(request) = context.request() else {
            return Ok(None);
        };

        let origin = context.events.get(request.turn.origin_event_id).await?;
        Ok(origin.and_then(|origin| self.answered(&request.turn, &origin)))
    }

    async fn route(&self, context: &ToolContext, draft: &MessageCreate) -> Result<Route> {
        if draft.text.is_none() && draft.files.is_empty() {
            return Err(MessageError::Empty.into());
        }

        let here = self.conversation(context).await?;
        let route = match (&draft.channel, here) {
            (None, Some(here)) => self.route_here(context, draft, here).await?,
            (None, None) => return Err(MessageError::ChannelRequired.into()),
            (Some(channel), Some(here)) if here.address.as_deref() == Some(channel.as_str()) => {
                self.route_here(context, draft, here).await?
            }
            (Some(channel), here) => self.route_elsewhere(context, draft, channel, here).await?,
        };

        route.accepts(context, draft)?;
        Ok(route)
    }

    async fn route_here(
        &self,
        context: &ToolContext,
        draft: &MessageCreate,
        here: AnsweredConversation,
    ) -> Result<Route> {
        let abilities = here.abilities();
        let checks = match &here.posting {
            Some((host, posting)) => self.check_files(context, draft, host, posting).await?,
            None => Vec::new(),
        };

        Ok(Route {
            destination: MessageDestination::Conversation(here.turn.spoken_by(context.speaker_user_id())),
            place: HERE.to_owned(),
            abilities,
            checks,
        })
    }

    async fn route_elsewhere(
        &self,
        context: &ToolContext,
        draft: &MessageCreate,
        channel: &ChannelAddress,
        here: Option<AnsweredConversation>,
    ) -> Result<Route> {
        let unknown = |hint: String| MessageError::UnknownChannel { channel: channel.to_string(), hint };
        let (host, target) = channel.parts().ok_or_else(|| unknown(String::new()))?;
        let channels = self.channels_of(host).ok_or_else(|| unknown(String::new()))?;
        let opened =
            channels.open_channel(&self.scope, &context.bot, target, context.origin.as_ref()).await?;
        let mut opened =
            opened.ok_or_else(|| unknown(format!(". It looks like {}", channels.target_hint())))?;
        let place = address(host, &opened.target);

        if let Some(here) = here.filter(|here| here.address.as_ref() == Some(&place)) {
            return self.route_here(context, draft, here).await;
        }

        let posting = channels.posting();
        let destination =
            MessageDestination::Channel { plugin: host.to_owned(), target: opened.target.clone() };
        opened.arguments.insert("text".to_owned(), text_of(draft));

        let mut checks = self.check_files(context, draft, host, &posting).await?;
        let abilities = posting.abilities();
        checks.push(posting_check(&self.scope, &context.bot, host, posting.permission, opened).await?);

        Ok(Route { destination, place, abilities, checks })
    }

    async fn check_files(
        &self,
        context: &ToolContext,
        draft: &MessageCreate,
        host: &str,
        posting: &Posting,
    ) -> Result<Vec<DeliveryCheck>> {
        let Some(files) = &posting.files else {
            return Ok(Vec::new());
        };
        let mut checks = Vec::new();

        for path in &draft.files {
            let carried = OpenedChannel {
                target: String::new(),
                arguments: [("path".to_owned(), path.as_str().into()), ("text".to_owned(), text_of(draft))]
                    .into_iter()
                    .collect(),
                requirements: ToolRequirements::default(),
            };
            let permission: ToolPermission = files.permission.clone();
            checks.push(posting_check(&self.scope, &context.bot, host, permission, carried).await?);
        }

        Ok(checks)
    }

    async fn keep_files(
        &self,
        context: &ToolContext,
        paths: &[FilePath],
        abilities: ChannelAbilities,
    ) -> Result<Vec<MessageFile>> {
        let Some(ability) = abilities.files else {
            return Ok(Vec::new());
        };
        let limit = usize::try_from(ability.max_bytes).unwrap_or(usize::MAX);
        let mut kept = Vec::new();

        for path in paths {
            let content = context.files()?.read(path, limit).await?;

            if content.len() > limit {
                let reason = format!("it's larger than {limit} bytes");
                return Err(WorkspaceError::File { path: path.to_string(), reason }.into());
            }

            let name = Path::new(path.as_str()).file_name().map(|name| name.to_string_lossy().into_owned());
            let file = MessageFile {
                id: Uuid::now_v7(),
                name: name.unwrap_or_else(|| path.to_string()),
                size: content.len() as u64,
            };
            files::create_message_file(context.events.db(), context.bot.id, &file, &content).await?;
            kept.push(file);
        }

        Ok(kept)
    }

    async fn count_hops(&self, context: &ToolContext) -> Result<u32> {
        let Some(request) = context.request() else {
            return Ok(0);
        };
        let origin = context.events.get(request.turn.origin_event_id).await?;
        let base = origin.map_or(1, |origin| origin.envelope.hops + u32::from(origin.kind().counts_as_hop));
        let spoken = count_other_causes(
            context.events.db(),
            request.chain_id(),
            BotMessageRequested::NAME,
            request.id(),
        )
        .await?;

        Ok(base.max(u32::try_from(spoken).unwrap_or(u32::MAX).saturating_add(1)))
    }

    async fn may_know(&self, context: &ToolContext, conversation_key: &str, actor: &str) -> Result<bool> {
        let actor = self.visibility.current_actor(conversation_key, actor).await?;
        Ok(actor == PUBLIC_MEMORY_ACTOR || actor == context.memory_actor_id)
    }

    async fn may_post(
        &self,
        context: &ToolContext,
        host: &str,
        channels: &dyn Channels,
        target: &str,
    ) -> Result<bool> {
        let origin = context.origin.as_ref();
        let Some(mut opened) = channels.open_channel(&self.scope, &context.bot, target, origin).await? else {
            return Ok(false);
        };
        opened.arguments.insert("text".to_owned(), Value::from(""));

        let permission = channels.posting().permission;
        let mut check = posting_check(&self.scope, &context.bot, host, permission, opened).await?;
        let arguments = std::mem::take(&mut check.arguments);
        let verdict = ToolUse::of(&check, origin).judge(self.scope.db(), arguments).await?;
        Ok(verdict != Verdict::Denied)
    }

    fn channels_of(&self, host: &str) -> Option<&dyn Channels> {
        self.context.registry.find(host)?.channels()
    }
}

impl Route {
    fn accepts(&self, context: &ToolContext, draft: &MessageCreate) -> Result {
        let place = || self.place.clone();
        let length = draft.text.as_ref().map_or(0, |text| text.chars().count());

        if let Some(limit) = self.abilities.max_characters.filter(|limit| length > *limit) {
            return Err(MessageError::TooLong { length, limit, place: place() }.into());
        }

        if draft.files.is_empty() {
            return Ok(());
        }

        let ability = self.abilities.files.ok_or_else(|| MessageError::TextOnly { place: place() })?;

        if draft.files.len() > ability.max_files {
            return Err(MessageError::TooManyFiles { limit: ability.max_files, place: place() }.into());
        }

        context.files().map(drop)
    }
}

fn text_of(draft: &MessageCreate) -> Value {
    draft.text.as_deref().unwrap_or_default().into()
}
