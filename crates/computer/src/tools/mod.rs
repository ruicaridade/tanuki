use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use tanuki_protocol::{
    EDIT_TOOL, FileToolCall, FileToolReply, LIST_TOOL, READ_TOOL, SEARCH_TOOL, ToolContent, WRITE_TOOL,
};
use tokio::task;
use uuid::Uuid;

use crate::error::{ComputerError, Result};

mod changes;
mod edit;
mod excerpt;
mod failure;
mod list;
mod matching;
mod paths;
mod read;
mod search;
mod seen;
mod storage;
mod walk;
mod write;

use failure::{Outcome, arguments, crashed};
use paths::Home;
use seen::Seen;

const TURNS_REMEMBERED: usize = 32;

pub struct FileTools {
    home: Home,
    turns: Mutex<HashMap<Uuid, (Instant, Arc<Seen>)>>,
}

impl FileTools {
    pub fn new(home: PathBuf) -> Self {
        Self { home: Home(home), turns: Mutex::default() }
    }

    pub async fn call(&self, name: &str, call: FileToolCall) -> Result<FileToolReply> {
        let tool = match name {
            READ_TOOL => read,
            LIST_TOOL => list,
            SEARCH_TOOL => search,
            WRITE_TOOL => write,
            EDIT_TOOL => edit,
            _ => return Err(ComputerError::UnknownTool),
        };

        let (home, seen) = (self.home.clone(), self.seen(call.turn));
        let outcome = task::spawn_blocking(move || tool(&home, &seen, &call)).await;

        Ok(match outcome.unwrap_or_else(|_| Err(crashed())) {
            Ok(content) => FileToolReply::Success(content),
            Err(error) => FileToolReply::Error(error),
        })
    }

    fn seen(&self, turn: Uuid) -> Arc<Seen> {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);

        if turns.len() >= TURNS_REMEMBERED
            && !turns.contains_key(&turn)
            && let Some(oldest) = turns.iter().min_by_key(|(_, (used, _))| *used).map(|(turn, _)| *turn)
        {
            turns.remove(&oldest);
        }

        let entry = turns.entry(turn).or_insert_with(|| (Instant::now(), Arc::default()));
        entry.0 = Instant::now();
        entry.1.clone()
    }
}

fn read(home: &Home, seen: &Seen, call: &FileToolCall) -> Outcome<Vec<ToolContent>> {
    read::read(home, seen, &arguments(call)?)
}

fn list(home: &Home, _: &Seen, call: &FileToolCall) -> Outcome<Vec<ToolContent>> {
    Ok(vec![ToolContent::text(list::list(home, &arguments(call)?)?)])
}

fn search(home: &Home, _: &Seen, call: &FileToolCall) -> Outcome<Vec<ToolContent>> {
    Ok(vec![ToolContent::text(search::search(home, &arguments(call)?)?)])
}

fn write(home: &Home, seen: &Seen, call: &FileToolCall) -> Outcome<Vec<ToolContent>> {
    Ok(vec![ToolContent::text(write::write(home, seen, &arguments(call)?)?)])
}

fn edit(home: &Home, seen: &Seen, call: &FileToolCall) -> Outcome<Vec<ToolContent>> {
    Ok(vec![ToolContent::text(edit::edit(home, seen, &arguments(call)?)?)])
}
