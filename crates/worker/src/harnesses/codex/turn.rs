use serde::Deserialize;
use serde_json::{Map, Value, json};
use tanuki_protocol::{HarnessResult, Progress, TurnUsage};

use crate::activity::detail;
use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::codex::PROGRAM;
use crate::harnesses::codex::server::{Notification, Server};
use crate::harnesses::codex::thread::{Turn, prompt};
use crate::harnesses::native::{NativeError, ProcessError, finished};

const TOOL_ITEMS: [&str; 5] =
    ["commandExecution", "mcpToolCall", "fileChange", "webSearch", "dynamicToolCall"];
const ITEM_STARTED: &str = "item/started";
const FOLLOWED: [&str; 5] = [
    ITEM_STARTED,
    "item/completed",
    "item/agentMessage/delta",
    "turn/completed",
    "thread/tokenUsage/updated",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Update {
    thread_id: Option<String>,
    turn_id: Option<String>,
    turn: Option<TurnState>,
    item: Option<Item>,
    #[serde(default)]
    delta: String,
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
    id: String,
    #[serde(default)]
    text: String,
    phase: Option<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Item {
    fn is_tool(&self) -> bool {
        TOOL_ITEMS.contains(&self.r#type.as_str())
    }

    fn tool(&self) -> &str {
        match self.r#type.as_str() {
            "commandExecution" => "shell",
            "fileChange" => "edit",
            "webSearch" => "web_search",
            other => self.rest.get("tool").and_then(Value::as_str).unwrap_or(other),
        }
    }

    fn detail(&self) -> Option<String> {
        match self.r#type.as_str() {
            "fileChange" => detail(self.rest.get("changes")?.get(0)?),
            "mcpToolCall" | "dynamicToolCall" => detail(self.rest.get("arguments")?),
            _ => {
                ["command", "query"].iter().find_map(|name| Some(self.rest.get(*name)?.as_str()?.to_owned()))
            }
        }
    }

    fn succeeded(&self) -> bool {
        !matches!(self.rest.get("status").and_then(Value::as_str), Some("failed" | "declined"))
    }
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
        usage: TurnUsage { cost_usd: None, ..TurnUsage::ZERO },
        total: None,
    };

    while !follower.advance().await? {}

    follower.usage.requests = follower.usage.requests.max(1);
    Ok(finished(follower.texts, follower.output, follower.turn.thread, follower.usage))
}

impl Follower<'_> {
    async fn advance(&mut self) -> Result<bool> {
        let Some((method, update)) = self.update().await? else {
            return Ok(false);
        };

        self.channel.narrator().write(&update.delta);

        if let Some(tokens) = update.token_usage {
            self.count(tokens).await?;
        }
        if let Some(item) = update.item {
            if method == ITEM_STARTED {
                self.start(&item);
            } else {
                self.complete(item).await?;
            }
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

    async fn update(&mut self) -> Result<Option<(String, Update)>, NativeError> {
        let Notification { method, params } = self.server.next().await?;
        if !FOLLOWED.contains(&method.as_str()) {
            return Ok(None);
        }

        let update = Update::deserialize(params)
            .map_err(|error| ProcessError::Unreadable { program: PROGRAM, error })?;
        let ours = update.thread_id.as_ref() == Some(&self.turn.thread)
            && update.turn_id.as_ref().is_none_or(|turn| *turn == self.turn.id);

        Ok(ours.then_some((method, update)))
    }

    async fn count(&mut self, tokens: Tokens) -> Result<()> {
        if tokens.total.is_some() && tokens.total == self.total {
            return Ok(());
        }
        self.total = tokens.total;

        let usage = TurnUsage::from(tokens.last);
        self.channel.send(Progress::UsageUpdated(usage)).await?;
        self.usage = self.usage + usage;

        if self.usage.requests > u64::from(self.channel.assignment().request_limit.get()) {
            return Err(NativeError::RequestLimit.into());
        }
        Ok(())
    }

    fn start(&self, item: &Item) {
        let narrator = self.channel.narrator();

        if item.is_tool() {
            narrator.start_tool(&item.id, item.tool(), item.detail());
        } else if item.r#type == "agentMessage" {
            narrator.start_text();
        }
    }

    async fn complete(&mut self, item: Item) -> Result<()> {
        if item.r#type == "agentMessage" && item.phase.as_deref() != Some("commentary") {
            self.output = item.text;
        } else if item.is_tool() {
            self.channel.narrator().finish_tool(&item.id, item.succeeded());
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
