use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use uuid::Uuid;

use crate::client::{Entry, ToolStatus};
use crate::editor::Editor;
use crate::errors::Result;
use crate::protocol::{Dialect, Text, Update};

const PARAGRAPH: &str = "\n\n";

pub struct Narration {
    editor: Arc<Editor>,
    session: String,
    origin: Uuid,
    texts: BTreeMap<u32, String>,
    tools: HashMap<u32, (ToolStatus, String)>,
    said: u32,
}

impl Narration {
    pub fn new(editor: Arc<Editor>, session: String, origin: Uuid) -> Self {
        Self { editor, session, origin, texts: BTreeMap::new(), tools: HashMap::new(), said: 0 }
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
        let mut rest = answer;

        for said in self.texts.values().map(|text| text.trim_end()).filter(|text| !text.is_empty()) {
            let unsaid = rest.strip_prefix(PARAGRAPH).unwrap_or(rest);
            rest = unsaid.strip_prefix(said).unwrap_or(rest);
        }

        match rest.strip_prefix(PARAGRAPH) {
            Some(next) => self.say(next),
            None if rest.len() < answer.len() => self.send(rest.to_owned()),
            None => self.say(answer),
        }
    }

    pub fn say(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }

        let separate = self.said > 0 && self.editor.dialect() == Dialect::First;
        self.said += 1;
        self.send(if separate { format!("{PARAGRAPH}{text}") } else { text.to_owned() })
    }

    fn follow_text(&mut self, id: u32, text: String) -> Result<()> {
        let known = self.texts.insert(id, text.clone());

        match known.as_deref().and_then(|known| text.strip_prefix(known)) {
            Some(rest) => self.send(rest.to_owned()),
            None => self.say(&text),
        }
    }

    fn follow_tool(&mut self, id: u32, tool: &str, detail: Option<String>, status: ToolStatus) -> Result<()> {
        let name = tool.replace('_', " ");
        let title = detail.map_or_else(|| name.clone(), |detail| format!("{name}: {detail}"));
        let state = (status, title.clone());
        let known = self.tools.insert(id, state.clone());

        if known.as_ref() == Some(&state) {
            return Ok(());
        }

        let tool_call_id = format!("{}-{id}", self.origin);
        let kind = "other";
        let status = match status {
            ToolStatus::Running => "in_progress",
            ToolStatus::Done => "completed",
            ToolStatus::Failed => "failed",
        };
        let update = match (self.editor.dialect(), known) {
            (Dialect::First, None) => Update::Tool { tool_call_id, title, kind, status },
            (Dialect::First, Some(_)) => {
                Update::ToolProgress { tool_call_id, title: Some(title), kind: None, status }
            }
            (Dialect::Second, _) => {
                Update::ToolProgress { tool_call_id, title: Some(title), kind: Some(kind), status }
            }
        };
        self.editor.update(&self.session, update)
    }

    fn send(&self, text: String) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }

        let message_id = match self.editor.dialect() {
            Dialect::First => None,
            Dialect::Second => Some(format!("{}-{}", self.origin, self.said)),
        };
        self.editor.update(&self.session, Update::Text { message_id, content: Text { text } })
    }
}
