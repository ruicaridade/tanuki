use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};
use tanuki_provider::programs::{Input, Lines, Reply, Talk};
use tanuki_provider::rig_core::completion::ToolDefinition;
use tanuki_provider::rig_core::message::AssistantContent;
use tanuki_provider::{ModelError, Uuid, async_trait};
use tempfile::TempDir;

use crate::command::SERVER;
use crate::failures::failure;
use crate::messages::{
    Block, Counted, Line, Message, Request, ServerRequest, Stream, initialize, refused, served, tool_result,
    tools, user,
};

const WRITTEN_BY_THE_PROGRAM: &str = "<synthetic>";

pub struct ClaudeTalk {
    lines: Lines,
    tools: Vec<Arc<ToolDefinition>>,
    streamed: HashSet<String>,
    asked: Vec<String>,
    arrived: HashMap<String, Call>,
    open: HashMap<String, Pending>,
    unread: HashSet<String>,
    is_message_whole: bool,
    _folder: TempDir,
}

struct Call {
    pending: Pending,
    content: AssistantContent,
}

struct Pending {
    request: String,
    message: Value,
}

#[derive(Default)]
struct Step {
    reply: Reply,
    counted: Counted,
    has_ended: bool,
}

impl ClaudeTalk {
    pub async fn start(
        mut lines: Lines,
        folder: TempDir,
        tools: Vec<Arc<ToolDefinition>>,
    ) -> Result<Self, ModelError> {
        lines.write(&initialize(&[SERVER])).await?;

        Ok(Self {
            lines,
            tools,
            streamed: HashSet::new(),
            asked: Vec::new(),
            arrived: HashMap::new(),
            open: HashMap::new(),
            unread: HashSet::new(),
            is_message_whole: false,
            _folder: folder,
        })
    }

    async fn tell(&mut self, input: Input) -> Result<(), ModelError> {
        if !input.parts.is_empty() {
            let steers = !self.open.is_empty();
            let id = Uuid::new_v4();
            if steers {
                self.unread.insert(id.to_string());
            }
            self.lines.write(&user(id, &input.parts, steers)).await?;
        }

        for answer in input.answers {
            if let Some(pending) = self.open.remove(answer.call.wire().as_ref()) {
                let line = served(&pending.request, &pending.message, tool_result(&answer));
                self.lines.write(&line).await?;
            }
        }
        Ok(())
    }

    async fn read(&mut self, step: &mut Step) -> Result<(), ModelError> {
        let line = self.lines.read().await?;
        let Ok(line) = serde_json::from_value(line) else {
            return Ok(());
        };

        match line {
            Line::StreamEvent { event } => self.follow(event, step),
            Line::Assistant { message } if message.model != WRITTEN_BY_THE_PROGRAM => {
                self.read_message(message, step);
            }
            Line::User { message } => self.drop_failed_calls(&message.content),
            Line::ControlRequest { request_id, request } => self.serve(request_id, request).await?,
            Line::ControlResponse { response } if response["subtype"] == "error" => {
                return Err(ModelError::Disconnected(format!("it refused to start: {}", response["error"])));
            }
            Line::CommandLifecycle { command_uuid, state } => {
                let is_known = self.unread.contains(&command_uuid);
                if is_known && state != "queued" {
                    self.unread.remove(&command_uuid);
                    step.has_ended &= state != "started";
                }
            }
            Line::Result { is_error: true, result, errors } => {
                return Err(failure(&result.unwrap_or_else(|| errors.join("; "))));
            }
            Line::Result { .. } => step.has_ended = true,
            Line::Assistant { .. } | Line::ControlResponse { .. } | Line::Other => {}
        }
        Ok(())
    }

    fn follow(&mut self, event: Stream, step: &mut Step) {
        match event {
            Stream::MessageStart { message } => {
                self.streamed.insert(message.id);
                self.is_message_whole = false;
                step.counted = message.usage;
            }
            Stream::MessageDelta { usage } => step.counted = usage.after(step.counted),
            Stream::MessageStop => {
                self.is_message_whole = true;
                step.reply.usage += step.counted.usage();
                step.counted = Counted::default();
            }
            Stream::Other => {}
        }
    }

    fn read_message(&mut self, message: Message, step: &mut Step) {
        if self.streamed.insert(message.id) {
            self.is_message_whole = true;
            step.reply.usage += message.usage.usage();
        }

        for block in message.content {
            match block {
                Block::Text { text } => step.reply.content.push(AssistantContent::text(text)),
                Block::ToolUse { id } => self.asked.push(id),
                Block::Other => {}
            }
        }
    }

    fn drop_failed_calls(&mut self, content: &Value) {
        let blocks = content.as_array().into_iter().flatten();
        let answered: HashSet<_> = blocks.filter_map(|block| block["tool_use_id"].as_str()).collect();

        self.asked.retain(|call| !answered.contains(call.as_str()));
    }

    async fn serve(&mut self, request_id: String, request: Request) -> Result<(), ModelError> {
        let Request { subtype, message: Some(message) } = request else {
            return self.lines.write(&refused(&request_id)).await;
        };
        if subtype != "mcp_message" {
            return self.lines.write(&refused(&request_id)).await;
        }

        let result = match message.method.as_str() {
            "initialize" => json!({
                "protocolVersion": message.params["protocolVersion"],
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
            }),
            "tools/list" => tools(&self.tools),
            "tools/call" => return self.receive(request_id, message).await,
            _ => json!({}),
        };
        self.lines.write(&served(&request_id, &message.id, result)).await
    }

    async fn receive(&mut self, request: String, message: ServerRequest) -> Result<(), ModelError> {
        let id = message.params["_meta"]["claudecode/toolUseId"].as_str().map(str::to_owned);
        let name = message.params["name"].as_str().unwrap_or_default();
        let tool = self.tools.iter().find(|tool| tool.name.as_str() == name);

        let (Some(id), Some(tool)) = (id, tool) else {
            return self.lines.write(&refused(&request)).await;
        };
        let arguments = message.params["arguments"].as_object().cloned().unwrap_or_default();
        let content = AssistantContent::tool_call(&id, tool.name.clone(), arguments.into());

        self.arrived.insert(id, Call { pending: Pending { request, message: message.id }, content });
        Ok(())
    }

    fn has_every_call(&self) -> bool {
        self.is_message_whole
            && !self.asked.is_empty()
            && self.asked.iter().all(|call| self.arrived.contains_key(call))
    }

    fn hand_over(&mut self) -> Vec<AssistantContent> {
        let mut calls = Vec::new();

        for id in self.asked.drain(..) {
            if let Some(call) = self.arrived.remove(&id) {
                self.open.insert(id, call.pending);
                calls.push(call.content);
            }
        }
        calls
    }
}

#[async_trait]
impl Talk for ClaudeTalk {
    async fn ask(&mut self, input: Input) -> Result<Reply, ModelError> {
        self.tell(input).await?;
        let mut step = Step::default();

        while !self.has_every_call() {
            if step.has_ended && self.unread.is_empty() {
                return Ok(step.reply);
            }
            self.read(&mut step).await?;
        }

        step.reply.content.extend(self.hand_over());
        Ok(step.reply)
    }
}
