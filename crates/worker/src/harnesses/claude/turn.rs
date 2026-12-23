use std::collections::HashSet;

use serde_json::{Value, json};
use tanuki_protocol::{HarnessResult, Progress};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::claude::PROGRAM;
use crate::harnesses::claude::messages::{AssistantMessage, HookInput, ResultMessage};
use crate::harnesses::claude::session::{Event, Session};
use crate::harnesses::native::{NativeError, finished};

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
            Event::Assistant(message) => follower.count(message).await?,
            Event::Hook { request, input } => {
                let answer = follower.steer(input).await?;
                session.answer(&request, answer).await?;
            }
            Event::Finished(result) => return follower.finish(result).await,
        }
    }
}

impl Follower<'_> {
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

        let steering = self.channel.send(Progress::Steer).await?.steering;
        if steering.is_empty() {
            return Ok(json!({}));
        }

        let messages = json!(steering);
        self.texts.extend(steering);
        Ok(json!({
            "hookSpecificOutput": {
                "hookEventName": input.hook_event_name,
                "additionalContext": format!("New user messages for this turn, in order:\n{messages}"),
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
        let usage = result
            .usage
            .unwrap_or_default()
            .usage(result.num_turns, self.tool_calls);

        Ok(finished(self.texts, output, result.session_id, usage))
    }

    async fn fail(&self, result: ResultMessage) -> Result<NativeError> {
        if let Some(usage) = result.usage.filter(|_| self.reported.is_empty()) {
            let usage = usage.usage(result.num_turns, self.tool_calls);
            self.channel.send(Progress::UsageUpdated(usage)).await?;
        }

        Ok(NativeError::Failed {
            program: PROGRAM,
            reason: result.subtype,
        })
    }
}
