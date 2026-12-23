use serde::Deserialize;
use serde_json::json;
use tanuki_protocol::{HarnessResult, Progress, TurnUsage};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::codex::PROGRAM;
use crate::harnesses::codex::server::{Notification, Server};
use crate::harnesses::codex::thread::{Turn, prompt};
use crate::harnesses::native::{NativeError, ProcessError, finished};

const TOOL_ITEMS: [&str; 5] = [
    "commandExecution",
    "mcpToolCall",
    "fileChange",
    "webSearch",
    "dynamicToolCall",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Update {
    thread_id: Option<String>,
    turn_id: Option<String>,
    turn: Option<TurnState>,
    item: Option<Item>,
    token_usage: Option<Tokens>,
}

#[derive(Deserialize)]
struct TurnState {
    id: String,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
struct Item {
    r#type: String,
    #[serde(default)]
    text: String,
    phase: Option<String>,
}

#[derive(Deserialize)]
struct Tokens {
    last: Counts,
    total: Option<Counts>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Counts {
    input_tokens: u64,
    output_tokens: u64,
    cached_input_tokens: u64,
    #[serde(default)]
    cache_write_input_tokens: u64,
}

impl From<Counts> for TurnUsage {
    fn from(counts: Counts) -> Self {
        Self {
            requests: 1,
            input_tokens: counts.input_tokens,
            output_tokens: counts.output_tokens,
            cache_read_tokens: counts.cached_input_tokens,
            cache_write_tokens: counts.cache_write_input_tokens,
            tool_calls: 0,
            cost_usd: None,
        }
    }
}

struct Follower<'a> {
    server: &'a mut Server,
    channel: &'a Channel,
    turn: Turn,
    texts: Vec<String>,
    output: String,
    usage: TurnUsage,
    total: Option<Counts>,
}

pub async fn follow(server: &mut Server, channel: &Channel, turn: Turn) -> Result<HarnessResult> {
    let mut follower = Follower {
        server,
        channel,
        turn,
        texts: vec![channel.assignment().text.clone()],
        output: String::new(),
        usage: TurnUsage {
            cost_usd: None,
            ..TurnUsage::ZERO
        },
        total: None,
    };

    while !follower.advance().await? {}

    follower.usage.requests = follower.usage.requests.max(1);
    Ok(finished(
        follower.texts,
        follower.output,
        follower.turn.thread,
        follower.usage,
    ))
}

impl Follower<'_> {
    async fn advance(&mut self) -> Result<bool> {
        let Some(update) = self.update().await? else {
            return Ok(false);
        };

        if let Some(tokens) = update.token_usage {
            self.count(tokens).await?;
        }
        if let Some(item) = update.item {
            self.complete(item).await?;
        }

        match update.turn {
            Some(state) if state.id == self.turn.id => match state.status.as_deref() {
                Some("completed") => Ok(true),
                status => Err(NativeError::Failed {
                    program: PROGRAM,
                    reason: status.unwrap_or("no status").to_owned(),
                }
                .into()),
            },
            _ => Ok(false),
        }
    }

    async fn update(&mut self) -> Result<Option<Update>, NativeError> {
        let Notification { method, params } = self.server.next().await?;
        if !["item/completed", "turn/completed", "thread/tokenUsage/updated"].contains(&method.as_str()) {
            return Ok(None);
        }

        let update = Update::deserialize(params).map_err(|error| ProcessError::Unreadable {
            program: PROGRAM,
            error,
        })?;
        let ours = update.thread_id.as_ref() == Some(&self.turn.thread)
            && update.turn_id.as_ref().is_none_or(|turn| *turn == self.turn.id);

        Ok(ours.then_some(update))
    }

    async fn count(&mut self, tokens: Tokens) -> Result<()> {
        if tokens.total.is_some() && tokens.total == self.total {
            return Ok(());
        }
        self.total = tokens.total;

        let usage = TurnUsage::from(tokens.last);
        self.channel.send(Progress::UsageUpdated(usage)).await?;
        self.usage = self.usage + usage;

        if self.usage.requests > u64::from(self.channel.assignment().request_limit) {
            return Err(NativeError::RequestLimit.into());
        }
        Ok(())
    }

    async fn complete(&mut self, item: Item) -> Result<()> {
        if item.r#type == "agentMessage" && item.phase.as_deref() != Some("commentary") {
            self.output = item.text;
        } else if TOOL_ITEMS.contains(&item.r#type.as_str()) {
            self.usage.tool_calls += 1;
            self.steer().await?;
        }

        Ok(())
    }

    async fn steer(&mut self) -> Result<()> {
        let steering = self.channel.send(Progress::Steer).await?.steering;
        if steering.is_empty() {
            return Ok(());
        }

        let params = json!({
            "threadId": self.turn.thread,
            "expectedTurnId": self.turn.id,
            "input": prompt(&steering.join("\n")),
        });
        self.server.request("turn/steer", params).await?;
        self.texts.extend(steering);

        Ok(())
    }
}
