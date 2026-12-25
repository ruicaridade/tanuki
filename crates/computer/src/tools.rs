use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use rig_agent::tool::ToolSet;
use rig_core::tool::{ToolContext, ToolResult};
use rig_tools::workspace::{Local, Root};
use rig_tools::{Edit, List, Read, Search, Seen, Write};
use tanuki_protocol::FileToolCall;
use uuid::Uuid;

use crate::error::{ComputerError, Result};

const TURNS_REMEMBERED: usize = 32;

pub struct FileTools {
    home: PathBuf,
    turns: Mutex<HashMap<Uuid, (Instant, Seen)>>,
}

impl FileTools {
    pub fn new(home: PathBuf) -> Self {
        Self { home, turns: Mutex::default() }
    }

    pub async fn call(&self, name: &str, call: FileToolCall) -> Result<ToolResult> {
        let tools = self.tools(self.seen(call.turn));
        if !tools.contains(name) {
            return Err(ComputerError::UnknownTool);
        }

        Ok(tools.execute(name, call.arguments.to_string(), &mut ToolContext::new()).await)
    }

    fn tools(&self, seen: Seen) -> ToolSet {
        let root = Root { workspace: Arc::new(Local), base: Some(self.home.clone()), confine: false };
        let mut tools = ToolSet::default();
        tools.add_tool(Read { root: root.clone(), seen: seen.clone() });
        tools.add_tool(List { root: root.clone() });
        tools.add_tool(Search { root: root.clone() });
        tools.add_tool(Write { root: root.clone(), seen: seen.clone() });
        tools.add_tool(Edit { root, seen });
        tools
    }

    fn seen(&self, turn: Uuid) -> Seen {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);

        if turns.len() >= TURNS_REMEMBERED
            && !turns.contains_key(&turn)
            && let Some(oldest) = turns.iter().min_by_key(|(_, (used, _))| *used).map(|(turn, _)| *turn)
        {
            turns.remove(&oldest);
        }

        let entry = turns.entry(turn).or_insert_with(|| (Instant::now(), Seen::default()));
        entry.0 = Instant::now();
        entry.1.clone()
    }
}
