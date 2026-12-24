use std::collections::HashMap;

use tanuki::db::storable_json;
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessMessage, MessageRole};
use tanuki::services::Visibility;

use crate::errors::MemoryError;
use crate::models::{Message, Reaction};
use crate::queries::{self, MessageCreate, TeamTurn, Transcript};
use crate::schema::{
    MemoryQuery, ReactionDetail, Speaker, TranscriptExcerpt, TranscriptMatch, TranscriptRead,
    TranscriptSearch,
};
use crate::snapshot::{MemoryResult, SNAPSHOT_BYTES, Snapshot, SnapshotReader};
use crate::tools::{MemoryTool, TeamMemoryTool};

const MAX_TEXT: usize = 200_000;
const REACTIONS: i64 = 5;

#[derive(Service)]
pub struct MemoryService {
    db: Db,
    reader: Dep<SnapshotReader>,
    visibility: Dep<dyn Visibility>,
}

impl MemoryService {
    pub async fn record(&self, context: &ToolContext, messages: &[HarnessMessage]) -> Result {
        let request = find_request(context);
        let conversation_key = request.as_ref().map(|request| &*request.turn.conversation_key);
        let actor = match conversation_key {
            Some(key) => self.visibility.settle_actor(key, &context.memory_actor_id).await?,
            None => context.memory_actor_id.clone(),
        };
        let recorded = queries::get_recorded(&self.db, &context.session_id).await?;
        let transcript = Transcript {
            bot_id: context.bot.id,
            session_id: &context.session_id,
            memory_actor_id: recorded.private_actor_id.as_ref().unwrap_or(&actor),
            conversation_key,
        };
        let public = transcript.memory_actor_id == PUBLIC_MEMORY_ACTOR;
        let last = messages.len().saturating_sub(1);
        let task = request.as_ref().and_then(|request| {
            Some(TeamTurn { team_id: request.turn.team_id?, task_id: request.turn.task_id? })
        });

        for (offset, message) in messages.iter().enumerate() {
            let draft = MessageCreate {
                position: i32::try_from(recorded.count).unwrap_or(i32::MAX).saturating_add(offset as i32),
                role: message.role.into(),
                said_by: match message.role {
                    MessageRole::Request => find_asker(context),
                    MessageRole::Response => Some(Speaker::Bot),
                },
                text: render(message, public),
                message: storable_json(message.raw.clone()),
                reply_to_request_id: request.as_ref().filter(|_| offset == last).map(On::id),
                task: task.filter(|_| offset == 0 || offset == last),
            };
            queries::create_message(&self.db, &transcript, draft).await?;
        }

        Ok(())
    }

    pub async fn query(&self, context: &ToolContext, query: MemoryQuery) -> Result<MemoryResult> {
        let (bot_id, actors) = (context.bot.id, visible_actors(context));

        if queries::get_snapshot_size(&self.db, bot_id, &actors, &query).await? > SNAPSHOT_BYTES {
            return Ok(MemoryResult::refused("History too large. Set conversation_id, since or before."));
        }

        let slot = self.reader.slot().await?;
        let snapshot = Snapshot {
            messages: queries::list_snapshot_messages(&self.db, bot_id, &actors, &query).await?,
            reactions: queries::list_snapshot_reactions(&self.db, bot_id, &actors, &query).await?,
        };
        self.reader.read(slot, snapshot, query.sql).await
    }

    pub async fn search(
        &self,
        context: &ToolContext,
        search: TranscriptSearch,
    ) -> Result<Vec<TranscriptMatch>> {
        let (bot_id, actors) = (context.bot.id, visible_actors(context));
        let found = queries::list_matches(&self.db, bot_id, &actors, &search.query, search.limit).await?;
        let mut reactions = self.reactions(&found).await?;

        Ok(found
            .into_iter()
            .map(|message| {
                let reactions = reactions.remove(&message.id).unwrap_or_default();
                message.matched(reactions)
            })
            .collect())
    }

    pub async fn read(&self, context: &ToolContext, target: TranscriptRead) -> Result<TranscriptExcerpt> {
        let (bot_id, actors) = (context.bot.id, visible_actors(context));
        let conversation_id = target.conversation_id.clone().into_inner();
        let total = queries::count_messages(&self.db, bot_id, &actors, &conversation_id).await?;

        if total == 0 {
            return Err(MemoryError::ConversationNotFound { id: conversation_id }.into());
        }

        let found = queries::list_messages(&self.db, bot_id, &actors, &target).await?;
        let mut reactions = self.reactions(&found).await?;
        let lines = found
            .into_iter()
            .map(|message| {
                let reactions = reactions.remove(&message.id).unwrap_or_default();
                message.transcribed(reactions)
            })
            .collect();

        Ok(TranscriptExcerpt { conversation_id, total, lines })
    }

    async fn reactions(&self, messages: &[Message]) -> Result<HashMap<Uuid, Vec<ReactionDetail>>> {
        let ids: Vec<Uuid> = messages.iter().map(|message| message.id).collect();
        let mut grouped: HashMap<Uuid, Vec<ReactionDetail>> = HashMap::new();

        for reaction in queries::list_reactions(&self.db, &ids, REACTIONS).await? {
            grouped.entry(reaction.message_id).or_default().push(Reaction::detail(reaction));
        }

        Ok(grouped)
    }
}

pub fn find_request(context: &ToolContext) -> Option<On<BotTurnRequested>> {
    context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>())
}

pub fn visible_actors(context: &ToolContext) -> Vec<String> {
    let mut actors = vec![PUBLIC_MEMORY_ACTOR.to_owned()];

    if context.memory_actor_id != PUBLIC_MEMORY_ACTOR {
        actors.push(context.memory_actor_id.clone());
    }

    actors
}

pub fn find_asker(context: &ToolContext) -> Option<Speaker> {
    let origin = context.origin.as_ref().and_then(|origin| origin.on::<dyn Conversational>());

    if origin.is_some_and(|origin| origin.author_bot_id().is_some()) {
        return Some(Speaker::Bot);
    }

    context.participants.all().iter().all(Option::is_some).then_some(Speaker::Person)
}

fn render(message: &HarnessMessage, public: bool) -> String {
    let omitted = |tool: &Option<String>| {
        tool.as_ref().is_some_and(|tool| {
            public
                || MemoryTool::declared()
                    .iter()
                    .chain(TeamMemoryTool::declared())
                    .any(|spec| spec.name == tool)
        })
    };
    let said: Vec<&str> = message
        .parts
        .iter()
        .filter(|part| !part.text.is_empty() && !omitted(&part.tool))
        .map(|part| part.text.as_str())
        .collect();

    said.join("\n").chars().filter(|letter| *letter != '\0').take(MAX_TEXT).collect()
}
