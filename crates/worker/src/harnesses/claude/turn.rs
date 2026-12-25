use std::collections::HashSet;

use serde_json::{Value, json};
use tanuki_protocol::{HarnessResult, Progress};

use crate::activity::detail;
use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::claude::PROGRAM;
use crate::harnesses::claude::command::STEERING;
use crate::harnesses::claude::messages::{
    AssistantMessage, Block, Delta, HookInput, ResultMessage, StreamEvent,
};
use crate::harnesses::claude::session::{Event, Session};
use crate::harnesses::native::{NativeError, finished};

const CORE_TOOLS: &str = "mcp__tanuki__";
const TURN_OVER: &str = "The turn is over";

struct Follower<'a> {
    channel: &'a Channel,
    texts: Vec<String>,
    tool_calls: u64,
    reported: HashSet<String>,
}

pub async fn follow(session: &mut Session, channel: &Channel) -> Result<HarnessResult> {
    let mut follower = Follower {
        channel,
        texts: vec![channel.assignment().text.clone()],
        tool_calls: 0,
        reported: HashSet::new(),
    };

    loop {
        match session.next().await? {
            Event::Assistant { message, delegated } => {
                if !delegated {
                    follower.narrate(&message.content);
                }
                follower.count(message).await?;
            }
            Event::ToolResults(results) => follower.narrate(&results),
            Event::Stream(event) => follower.write(event),
            Event::Hook { request, input } => {
                let answer = follower.steer(input).await?;
                session.answer(&request, answer).await?;
            }
            Event::Finished(result) if result.answers_nothing() => {}
            Event::Finished(result) => return follower.finish(result).await,
        }
    }
}

impl Follower<'_> {
    fn narrate(&self, blocks: &[Block]) {
        let narrator = self.channel.narrator();

        for block in blocks {
            match block {
                Block::ToolUse { id, name, input } => narrator.start_tool(id, plain(name), detail(input)),
                Block::ToolResult { tool_use_id, is_error } => {
                    narrator.finish_tool(tool_use_id, *is_error != Some(true));
                }
                Block::Other => {}
            }
        }
    }

    fn write(&self, event: StreamEvent) {
        match event {
            StreamEvent::ContentBlockStart => self.channel.narrator().start_text(),
            StreamEvent::ContentBlockDelta { delta: Delta::TextDelta { text } } => {
                self.channel.narrator().write(&text);
            }
            StreamEvent::ContentBlockDelta { delta: Delta::Other } | StreamEvent::Other => {}
        }
    }

    async fn count(&mut self, message: AssistantMessage) -> Result<()> {
        let calls = message.tool_calls();
        self.tool_calls += calls;

        let (Some(usage), Some(id)) = (message.usage, message.id) else {
            return Ok(());
        };
        if self.reported.insert(id) {
            let usage = usage.usage(1, calls);
            self.channel.send(Progress::UsageUpdated(usage)).await?;
        }

        Ok(())
    }

    async fn steer(&mut self, input: HookInput) -> Result<Value> {
        if input.agent_id.is_some() {
            return Ok(json!({}));
        }

        let receipt = self.channel.send(Progress::Steer).await?;
        if receipt.ended {
            return Ok(json!({"continue": false, "stopReason": TURN_OVER}));
        }

        let steering = receipt.steering;
        if steering.is_empty() {
            return Ok(json!({}));
        }

        let messages = json!(steering);
        self.texts.extend(steering);
        Ok(json!({
            "hookSpecificOutput": {
                "hookEventName": input.hook_event_name,
                "additionalContext": format!("{STEERING}\n{messages}"),
            },
        }))
    }

    async fn finish(self, result: ResultMessage) -> Result<HarnessResult> {
        if result.is_error {
            return Err(self.fail(result).await?.into());
        }

        let output = match result.structured_output {
            Value::Null => result.result.unwrap_or_default(),
            structured => structured.to_string(),
        };
        let usage = result.usage.unwrap_or_default().usage(result.num_turns, self.tool_calls);

        Ok(finished(self.texts, output, result.session_id, usage))
    }

    async fn fail(&self, result: ResultMessage) -> Result<NativeError> {
        if let Some(usage) = result.usage.filter(|_| self.reported.is_empty()) {
            let usage = usage.usage(result.num_turns, self.tool_calls);
            self.channel.send(Progress::UsageUpdated(usage)).await?;
        }

        Ok(NativeError::Failed { program: PROGRAM, reason: result.subtype })
    }
}

fn plain(tool: &str) -> &str {
    match tool {
        "Read" => "read",
        "Glob" | "Grep" => "search_files",
        "Edit" => "edit",
        "Write" => "write",
        "Bash" => "shell",
        "WebFetch" => "web_fetch",
        "TodoWrite" => "todo_write",
        "Agent" => "subagent",
        "Skill" => "skill",
        other => other.strip_prefix(CORE_TOOLS).unwrap_or(other),
    }
}
