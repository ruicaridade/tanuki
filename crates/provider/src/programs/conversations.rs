use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use rig_core::completion::{CompletionRequest, CompletionResponse, ToolDefinition, Usage};
use rig_core::message::{Api, AssistantContent, Message, Origin, ToolResult};
use serde_json::Value;
use tanuki_protocol::BotThinking;
use tokio::time::{Instant, sleep};
use tracing::info;
use uuid::Uuid;

use super::parts::Part;
use super::transcript::{Item, write_out};
use crate::{Chat, ModelError, ModelRequest};

const KEPT_FOR: Duration = Duration::from_mins(30);
const MOST_KEPT: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub bot: Uuid,
    pub model: String,
    pub thinking: BotThinking,
    pub instructions: String,
    pub tools: Vec<Arc<ToolDefinition>>,
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub answers: Vec<ToolResult>,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub content: Vec<AssistantContent>,
    pub usage: Usage,
}

#[async_trait]
pub trait Program: Send + Sync + 'static {
    type Talk: Talk;

    fn name(&self) -> &'static str;

    async fn open(&self, opening: &Opening) -> Result<Self::Talk, ModelError>;
}

#[async_trait]
pub trait Talk: Send + 'static {
    async fn ask(&mut self, input: Input) -> Result<Reply, ModelError>;
}

pub struct Conversations<P: Program>(Arc<Pool<P>>);

struct Pool<P: Program> {
    program: P,
    kept: Mutex<Vec<Kept<P::Talk>>>,
}

struct Kept<T> {
    opening: Opening,
    heard: Vec<u64>,
    calls: HashSet<String>,
    talk: T,
    since: Instant,
}

struct Conversation<P: Program> {
    pool: Arc<Pool<P>>,
    bot: Uuid,
    model: String,
    thinking: BotThinking,
}

impl<P: Program> Conversations<P> {
    pub fn new(program: P) -> Self {
        Self(Arc::new(Pool { program, kept: Mutex::new(Vec::new()) }))
    }

    pub fn chat(&self, wanted: ModelRequest<'_>) -> impl Chat + use<P> {
        Conversation {
            pool: self.0.clone(),
            bot: wanted.bot,
            model: wanted.model.to_owned(),
            thinking: wanted.thinking,
        }
    }

    pub fn forget(&self, bot: Uuid) {
        self.0.kept().retain(|kept| kept.opening.bot != bot);
    }
}

impl<P: Program> Pool<P> {
    fn kept(&self) -> MutexGuard<'_, Vec<Kept<P::Talk>>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, opening: &Opening, items: &[Item]) -> Option<Kept<P::Talk>> {
        let digests: Vec<_> = items.iter().map(Item::digest).collect();
        let mut kept = self.kept();
        let longest = kept
            .iter()
            .enumerate()
            .filter(|(_, kept)| kept.opening == *opening && kept.continues_as(&digests, items))
            .max_by_key(|(_, kept)| kept.heard.len())
            .map(|(place, _)| place)?;

        Some(kept.swap_remove(longest))
    }

    fn keep(self: &Arc<Self>, talk: Kept<P::Talk>) {
        let mut kept = self.kept();
        kept.push(talk);
        kept.sort_by_key(|kept| kept.since);
        let excess = kept.len().saturating_sub(MOST_KEPT);
        kept.drain(..excess);

        tokio::spawn(expire(Arc::downgrade(self)));
    }

    async fn ask(self: &Arc<Self>, opening: Opening, items: &[Item]) -> Result<Reply, ModelError> {
        if let Some(mut kept) = self.take(&opening, items) {
            let input = go_on(&items[kept.heard.len()..]);

            match kept.talk.ask(input).await {
                Ok(reply) => {
                    self.settle(opening, items, &reply, kept.talk);
                    return Ok(reply);
                }
                Err(ModelError::Disconnected(reason)) => {
                    info!(program = self.program.name(), reason, "starting the conversation again");
                }
                Err(error) => return Err(error),
            }
        }

        let mut talk = self.program.open(&opening).await?;
        let reply = talk.ask(Input { answers: Vec::new(), parts: write_out(items) }).await?;
        self.settle(opening, items, &reply, talk);
        Ok(reply)
    }

    fn settle(self: &Arc<Self>, opening: Opening, items: &[Item], reply: &Reply, talk: P::Talk) {
        if opening.tools.is_empty() {
            return;
        }

        let replied = Item::of_reply(&reply.content);
        let calls = replied.iter().filter_map(|item| match item {
            Item::Called { id, .. } => Some(id.clone()),
            _ => None,
        });

        self.keep(Kept {
            opening,
            calls: calls.collect(),
            heard: items.iter().chain(&replied).map(Item::digest).collect(),
            talk,
            since: Instant::now(),
        });
    }
}

impl<T> Kept<T> {
    fn continues_as(&self, digests: &[u64], items: &[Item]) -> bool {
        if !digests.starts_with(&self.heard) || digests.len() == self.heard.len() {
            return false;
        }

        let added = &items[self.heard.len()..];
        let answered: HashSet<_> = added
            .iter()
            .filter_map(|item| match item {
                Item::Answered(result) => Some(result.call.wire()),
                _ => None,
            })
            .collect();
        let has_other_calls = added.iter().any(|item| matches!(item, Item::Called { .. }));

        !has_other_calls
            && answered.len() == self.calls.len()
            && self.calls.iter().all(|call| answered.contains(call.as_str()))
    }
}

#[async_trait]
impl<P: Program> Chat for Conversation<P> {
    fn name(&self) -> &str {
        self.pool.program.name()
    }

    async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        let instructions: Vec<_> = request
            .chat_history
            .iter()
            .filter_map(|message| match message.as_ref() {
                Message::System { content } => Some(content.as_str()),
                _ => None,
            })
            .collect();
        let opening = Opening {
            bot: self.bot,
            model: self.model.clone(),
            thinking: self.thinking,
            instructions: instructions.join("\n\n"),
            tools: request.tools,
        };
        let items = Item::read(&request.chat_history);
        let reply = self.pool.ask(opening, &items).await?;
        let name = self.pool.program.name();
        let origin = Origin::new(Api::from_static(name), name, &self.model);

        Ok(CompletionResponse::new(reply.content, reply.usage, origin, Value::Null))
    }
}

fn go_on(added: &[Item]) -> Input {
    let mut input = Input::default();

    for item in added {
        match item {
            Item::Answered(result) => input.answers.push(result.clone()),
            Item::Told(part) => input.parts.push(part.clone()),
            Item::Said(text) => input.parts.push(Part::Text(format!("[You then wrote: {text}]"))),
            Item::Called { .. } => {}
        }
    }

    input
}

async fn expire<P: Program>(pool: Weak<Pool<P>>) {
    sleep(KEPT_FOR).await;

    if let Some(pool) = pool.upgrade() {
        pool.kept().retain(|kept| kept.since.elapsed() < KEPT_FOR);
    }
}
