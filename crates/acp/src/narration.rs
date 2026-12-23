use std::collections::HashMap;

use uuid::Uuid;

use crate::client::{Entry, ToolStatus};
use crate::editor::Editor;
use crate::errors::Result;
use crate::protocol::{SessionUpdate, Text, Update};

const PARAGRAPH: &str = "\n\n";

pub struct Narration<'a> {
    editor: &'a Editor,
    session: &'a str,
    message: Uuid,
    texts: HashMap<u32, String>,
    tools: HashMap<u32, (ToolStatus, String)>,
    latest: String,
    spoken: bool,
}

impl<'a> Narration<'a> {
    pub fn new(editor: &'a Editor, session: &'a str, message: Uuid) -> Self {
        Self {
            editor,
            session,
            message,
            texts: HashMap::new(),
            tools: HashMap::new(),
            latest: String::new(),
            spoken: false,
        }
    }

    pub fn follow(&mut self, entries: Vec<Entry>) -> Result<()> {
        for entry in entries {
            match entry {
                Entry::Text { id, text } => self.follow_text(id, text)?,
                Entry::Tool { id, tool, detail, status } => self.follow_tool(id, &tool, detail, status)?,
            }
        }

        Ok(())
    }

    pub fn finish(&mut self, answer: &str) -> Result<()> {
        let said = self.latest.trim_end();

        match answer.strip_prefix(said) {
            Some(rest) if !said.is_empty() => self.send(rest.to_owned()),
            _ => self.say(answer),
        }
    }

    pub fn say(&mut self, text: &str) -> Result<()> {
        let separator = if self.spoken { PARAGRAPH } else { "" };
        self.send(format!("{separator}{text}"))
    }

    fn follow_text(&mut self, id: u32, text: String) -> Result<()> {
        let known = self.texts.insert(id, text.clone());
        self.latest.clone_from(&text);

        match known.as_deref().and_then(|known| text.strip_prefix(known)) {
            Some(rest) => self.send(rest.to_owned()),
            None => self.say(&text),
        }
    }

    fn follow_tool(&mut self, id: u32, tool: &str, detail: Option<String>, status: ToolStatus) -> Result<()> {
        let name = tool.replace('_', " ");
        let title = detail.map_or_else(|| name.clone(), |detail| format!("{name}: {detail}"));
        let known = self.tools.insert(id, (status, title.clone()));
        let tool_call_id = format!("{}-{id}", self.message);
        let progress = match status {
            ToolStatus::Running => "in_progress",
            ToolStatus::Done => "completed",
            ToolStatus::Failed => "failed",
        };

        match known {
            Some(known) if known == (status, title.clone()) => Ok(()),
            Some(_) => self.update(Update::ToolProgress { tool_call_id, title, status: progress }),
            None => self.update(Update::Tool { tool_call_id, title, kind: "other", status: progress }),
        }
    }

    fn send(&mut self, text: String) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }

        self.spoken = true;
        self.update(Update::Text { content: Text { text } })
    }

    fn update(&self, update: Update) -> Result<()> {
        self.editor.notify("session/update", SessionUpdate { session_id: self.session, update })
    }
}
