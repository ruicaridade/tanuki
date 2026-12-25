use std::path::Path;

use serde_json::Value;
use tanuki::context::Context;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::plugin::channels::posting_check;
use tanuki::plugin::{Channel, Channels, OpenedChannel, Posting};
use tanuki::prelude::*;
use tanuki::schema::channel::{ChannelAbilities, ChannelAddress, ChannelListItem, address};
use tanuki::schema::permission::{Decision, ToolPermission};
use tanuki::services::{Bots, WorkspaceError};
use tanuki::text;
use tanuki::tool::FurtherCheck;
use tanuki::turn::ToolRequirements;

use crate::policy::{ToolUse, Verdict, decide};
use crate::queries::control::find_control_for_update;
use crate::queries::event::count_other_causes;
use crate::queries::message_file as files;
use crate::services::VisibilityService;

pub const SEND_MESSAGE: &str = "send_message";

const HERE: &str = "the conversation you're answering";
const TURN_OVER: &str = "Your turn is over. Write nothing more.";
const LISTED_CHANNELS: usize = 50;
const WAITING_FILES: usize = 100;
const WAITING_BYTES: usize = 200 * 1024 * 1024;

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
        "Nothing was sent. {channel:?} isn't a channel you may write in. Copy an address from \
        list_channels, or ask an owner of this bot to allow another one{hint}"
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
    #[error("Nothing was sent. The files in a message can have {limit} bytes together. Send fewer at once")]
    TooManyBytes { limit: usize },
    #[error(
        "Nothing was sent. Files from your earlier messages are still waiting to be posted, so there's no \
        room for more. Send the text alone, or try again later"
    )]
    TooManyWaiting,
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
    #[schemars(
        description = "Set it to true on your last message to end your turn with it. On its own, without \
        text or files, it ends your turn and sends nothing"
    )]
    pub end_turn: bool,
}

#[schema]
pub struct SentMessage {
    #[schemars(description = "Where the message went. Empty when you sent nothing")]
    pub sent_to: Option<String>,
    pub next: Option<String>,
}

pub struct AnsweredConversation {
    pub turn: Turn,
    pub hops: u32,
    pub address: Option<String>,
    posting: Option<(String, Posting)>,
}

struct Route {
    destination: MessageDestination,
    place: String,
    abilities: ChannelAbilities,
    checks: Vec<FurtherCheck>,
}

#[derive(Service)]
pub struct MessageService {
    scope: Scope,
    context: Dep<Context>,
    visibility: Dep<VisibilityService>,
    bots: Dep<dyn Bots>,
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

        if request.isolated
            || turn.task_id.is_some()
            || request.answers_in_thread()
            || registry.is_internal(turn.origin_plugin.as_deref())
        {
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

    pub async fn abilities(
        &self,
        here: &AnsweredConversation,
        works_on_files: bool,
    ) -> Result<ChannelAbilities> {
        match &here.posting {
            Some((host, posting)) => self.permitted(here.turn.bot_id, host, posting, works_on_files).await,
            None => Ok(ChannelAbilities::default()),
        }
    }

    pub async fn check(&self, context: &ToolContext, draft: &MessageCreate) -> Result<Vec<FurtherCheck>> {
        if ends_quietly(context, draft) {
            return Ok(Vec::new());
        }

        Ok(self.route(context, draft).await?.checks)
    }

    pub async fn send(&self, context: &ToolContext, draft: MessageCreate) -> Result<SentMessage> {
        if ends_quietly(context, &draft) {
            context.events.emit(BotMessageDeclined { bot_id: context.bot.id }).await?;
            return Ok(SentMessage { sent_to: None, next: Some(TURN_OVER.to_owned()) });
        }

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

        Ok(SentMessage { sent_to: Some(route.place), next: draft.end_turn.then(|| TURN_OVER.to_owned()) })
    }

    pub async fn list_channels(&self, context: &ToolContext) -> Result<Vec<ChannelListItem>> {
        let here = self.conversation(context).await?;
        let current = here.as_ref().and_then(|here| here.address.clone());
        let works_on_files = context.workspace.is_some();
        let mut found = Vec::new();

        if let (Some(here), Some(channel)) = (&here, &current) {
            found.push(ChannelListItem {
                channel: channel.clone(),
                label: HERE.to_owned(),
                current: true,
                abilities: self.abilities(here, works_on_files).await?,
            });
        }

        for plugin in self.context.registry.plugins() {
            let Some(channels) = plugin.channels() else {
                continue;
            };
            let abilities =
                self.permitted(context.bot.id, plugin.name(), &channels.posting(), works_on_files).await?;

            for channel in channels.list_channels(&self.scope, &context.bot).await? {
                let channel_address = address(plugin.name(), &channel.target);

                if current.as_ref() == Some(&channel_address)
                    || !self.may_know(&context.memory_actor_id, &channel).await?
                    || !self.may_post(context, plugin.name(), channels, &channel.target).await?
                {
                    continue;
                }

                found.push(ChannelListItem {
                    channel: channel_address,
                    label: channel.label,
                    current: false,
                    abilities,
                });

                if found.len() >= LISTED_CHANNELS {
                    return Ok(found);
                }
            }
        }

        Ok(found)
    }

    pub async fn find_label(&self, lost: &BotMessageFailed) -> Result<Option<String>> {
        let (Some(channels), Some(bot)) =
            (self.channels_of(&lost.plugin), self.bots.find(lost.bot_id).await?)
        else {
            return Ok(None);
        };
        let Some(channel) = channels.describe_channel(&self.scope, &bot, &lost.target).await? else {
            return Ok(None);
        };

        let reader = self.find_reader(lost.message_id).await?;
        Ok(self.may_know(&reader, &channel).await?.then_some(channel.label))
    }

    pub async fn list_sent(&self, request_id: Uuid) -> Result<Vec<On<BotMessageRequested>>> {
        self.scope.events().list_caused(request_id).await
    }

    pub async fn has_ended(&self, request_id: Uuid) -> Result<bool> {
        let events = self.scope.events();

        if events.exists_caused(request_id, &[BotMessageDeclined::NAME]).await? {
            return Ok(true);
        }

        Ok(self.list_sent(request_id).await?.iter().any(|message| message.ends_turn))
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

        match (&draft.channel, here) {
            (None, Some(here)) => self.route_here(context, draft, here).await,
            (None, None) => Err(MessageError::ChannelRequired.into()),
            (Some(channel), Some(here)) if here.address.as_deref() == Some(channel.as_str()) => {
                self.route_here(context, draft, here).await
            }
            (Some(channel), here) => self.route_elsewhere(context, draft, channel, here).await,
        }
    }

    async fn route_here(
        &self,
        context: &ToolContext,
        draft: &MessageCreate,
        here: AnsweredConversation,
    ) -> Result<Route> {
        let abilities = here.posting.as_ref().map(|(_, posting)| posting.abilities()).unwrap_or_default();
        require_fit(context, draft, abilities, HERE)?;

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
        let refused = |hint: String| MessageError::UnknownChannel { channel: channel.to_string(), hint };
        let (host, target) = channel.parts().ok_or_else(|| refused(String::new()))?;
        let channels = self.channels_of(host).ok_or_else(|| refused(String::new()))?;
        let posting = channels.posting();
        let abilities = posting.abilities();
        require_fit(context, draft, abilities, channel)?;

        let refused = refused(format!(
            ". It takes the permission {}. For an address that starts with {host}: {}",
            &*posting.permission.name,
            channels.target_hint()
        ));
        let opened =
            channels.open_channel(&self.scope, &context.bot, target, context.origin.as_ref()).await?;
        let Some(mut opened) = opened else {
            return Err(refused.into());
        };
        let place = address(host, &opened.target);

        if let Some(here) = here.filter(|here| here.address.as_ref() == Some(&place)) {
            return self.route_here(context, draft, here).await;
        }

        let destination =
            MessageDestination::Channel { plugin: host.to_owned(), target: opened.target.clone() };
        opened.arguments.insert("text".to_owned(), text_of(draft));

        let files = self.check_files(context, draft, host, &posting).await?;
        let delivery = posting_check(&self.scope, &context.bot, host, posting.permission, opened).await?;
        let channel_check = FurtherCheck { delivery, refusal: refused.to_string() };
        let checks = [channel_check].into_iter().chain(files).collect();

        Ok(Route { destination, place, abilities, checks })
    }

    async fn check_files(
        &self,
        context: &ToolContext,
        draft: &MessageCreate,
        host: &str,
        posting: &Posting,
    ) -> Result<Vec<FurtherCheck>> {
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
            let refusal = format!(
                "Nothing was sent. You may not share {:?}. An owner of this bot can grant the \
                permission {}. You can still send text without files",
                path.as_str(),
                &*permission.name
            );
            let delivery = posting_check(&self.scope, &context.bot, host, permission, carried).await?;
            checks.push(FurtherCheck { delivery, refusal });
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
        let total_limit = usize::try_from(ability.max_total_bytes).unwrap_or(usize::MAX).min(WAITING_BYTES);
        let mut total = 0;
        let mut found = Vec::new();

        for path in paths {
            let content = context.files()?.read(path, limit).await?;

            if content.len() > limit {
                let reason = format!("it's larger than {limit} bytes");
                return Err(WorkspaceError::File { path: path.to_string(), reason }.into());
            }

            total += content.len();

            if total > total_limit {
                return Err(MessageError::TooManyBytes { limit: total_limit }.into());
            }

            let name = Path::new(path.as_str()).file_name().map(|name| name.to_string_lossy().into_owned());
            let file = MessageFile {
                id: Uuid::now_v7(),
                name: name.unwrap_or_else(|| path.to_string()),
                size: content.len() as u64,
            };
            found.push((file, content));
        }

        if found.is_empty() {
            return Ok(Vec::new());
        }

        self.require_room(context, found.len(), total).await?;
        let mut kept = Vec::new();

        for (file, content) in found {
            files::create_message_file(context.events.db(), context.bot.id, &file, &content).await?;
            kept.push(file);
        }

        Ok(kept)
    }

    async fn require_room(&self, context: &ToolContext, count: usize, bytes: usize) -> Result {
        let (db, bot_id) = (context.events.db(), context.bot.id);
        find_control_for_update(db, bot_id).await?;

        let waiting = files::get_waiting_files(db, bot_id).await?;
        let after = |waiting: i64, added: usize| usize::try_from(waiting).unwrap_or(0).saturating_add(added);

        if after(waiting.count, count) > WAITING_FILES || after(waiting.bytes, bytes) > WAITING_BYTES {
            return Err(MessageError::TooManyWaiting.into());
        }

        Ok(())
    }

    async fn permitted(
        &self,
        bot_id: Uuid,
        host: &str,
        posting: &Posting,
        works_on_files: bool,
    ) -> Result<ChannelAbilities> {
        let text_only = ChannelAbilities { files: None, ..posting.abilities() };
        let Some(files) = posting.files.as_ref().filter(|_| works_on_files) else {
            return Ok(text_only);
        };

        match decide(self.scope.db(), bot_id, host, &files.permission.name).await? {
            Decision::Allow | Decision::Approval => Ok(posting.abilities()),
            Decision::Deny => Ok(text_only),
        }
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

    async fn may_know(&self, reader: &str, channel: &Channel) -> Result<bool> {
        let actor =
            self.visibility.current_actor(&channel.conversation_key, &channel.memory_actor_id).await?;
        Ok(actor == PUBLIC_MEMORY_ACTOR || actor == reader)
    }

    async fn find_reader(&self, message_id: Uuid) -> Result<String> {
        let events = self.scope.events();
        let cause = events.get(message_id).await?.and_then(|message| message.envelope.causation_id);
        let request = match cause {
            Some(cause) => events.get_as::<BotTurnRequested>(cause).await?,
            None => None,
        };

        match request.filter(|request| request.turn.delivery == TurnDelivery::Origin) {
            Some(request) => {
                let conversation = &request.turn.conversation_key;
                self.visibility.current_actor(conversation, &request.memory_actor_id).await
            }
            None => Ok(PUBLIC_MEMORY_ACTOR.to_owned()),
        }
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

fn require_fit(
    context: &ToolContext,
    draft: &MessageCreate,
    abilities: ChannelAbilities,
    place: &str,
) -> Result {
    let place = || place.to_owned();
    let length = draft.text.as_ref().map_or(0, |text| text.chars().count());

    if let Some(limit) = abilities.max_characters.filter(|limit| length > *limit) {
        return Err(MessageError::TooLong { length, limit, place: place() }.into());
    }

    if draft.files.is_empty() {
        return Ok(());
    }

    let ability = abilities.files.ok_or_else(|| MessageError::TextOnly { place: place() })?;

    if draft.files.len() > ability.max_files {
        return Err(MessageError::TooManyFiles { limit: ability.max_files, place: place() }.into());
    }

    context.files().map(drop)
}

fn ends_quietly(context: &ToolContext, draft: &MessageCreate) -> bool {
    let says_nothing = draft.text.is_none() && draft.files.is_empty() && draft.channel.is_none();
    draft.end_turn && says_nothing && context.request().is_some()
}

fn text_of(draft: &MessageCreate) -> Value {
    draft.text.as_deref().unwrap_or_default().into()
}
