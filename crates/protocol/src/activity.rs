use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const ENTRIES: usize = 100;
const TEXT: usize = 32 * 1024;
const TOTAL: usize = 64 * 1024;
const NAME: usize = 100;
const DETAIL: usize = 160;

pub const TURN_ENTRIES: u32 = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnActivity {
    pub entries: Vec<ActivityEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityEntry {
    Text { id: u32, text: String },
    Tool { id: u32, tool: String, detail: Option<String>, status: ToolStatus },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
}

impl TurnActivity {
    pub fn told(text: &str) -> Self {
        Self { entries: vec![ActivityEntry::Text { id: 0, text: text.to_owned() }] }
    }

    pub fn bounded(self) -> Self {
        let mut size = 0;
        let fits = |entry: &ActivityEntry| {
            size += entry.size();
            size <= TOTAL
        };

        let mut entries: Vec<_> = self
            .entries
            .into_iter()
            .rev()
            .take(ENTRIES)
            .map(ActivityEntry::bounded)
            .take_while(fits)
            .collect();
        entries.reverse();
        Self { entries }
    }

    pub fn without_text(mut self) -> Self {
        self.entries.retain(|entry| matches!(entry, ActivityEntry::Tool { .. }));
        self
    }

    pub fn joined(turns: impl IntoIterator<Item = Self>) -> Self {
        let entries = turns
            .into_iter()
            .zip((0..).step_by(TURN_ENTRIES as usize))
            .flat_map(|(turn, first)| turn.entries.into_iter().map(move |entry| entry.shifted(first)));
        Self { entries: entries.collect() }
    }
}

impl ActivityEntry {
    pub fn shifted(self, by: u32) -> Self {
        match self {
            Self::Text { id, text } => Self::Text { id: id.saturating_add(by), text },
            Self::Tool { id, tool, detail, status } => {
                Self::Tool { id: id.saturating_add(by), tool, detail, status }
            }
        }
    }

    fn bounded(self) -> Self {
        match self {
            Self::Text { id, text } => Self::Text { id, text: shortened(&text, TEXT) },
            Self::Tool { id, tool, detail, status } => Self::Tool {
                id,
                tool: shortened(&tool, NAME),
                detail: detail.map(|detail| shortened(&detail, DETAIL)),
                status,
            },
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::Text { text, .. } => text.len(),
            Self::Tool { tool, detail, .. } => tool.len() + detail.as_ref().map_or(0, String::len),
        }
    }
}

fn shortened(text: &str, limit: usize) -> String {
    text[..text.floor_char_boundary(limit)].replace('\0', "")
}
