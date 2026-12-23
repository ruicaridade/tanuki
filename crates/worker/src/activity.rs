use std::collections::HashMap;

use serde_json::Value;
use tanuki_protocol::{ActivityEntry, ToolStatus, TurnActivity};
use tokio::sync::watch;

const LONGEST_TEXT: usize = 32 * 1024;
const TELLING: [&str; 9] =
    ["description", "command", "file_path", "path", "pattern", "query", "url", "title", "name"];

pub struct Narrator {
    watched: bool,
    story: watch::Sender<Story>,
}

#[derive(Default)]
struct Story {
    activity: TurnActivity,
    told: u32,
    calls: HashMap<String, u32>,
    finished_text: bool,
}

impl Narrator {
    pub fn new(watched: bool) -> Self {
        Self { watched, story: watch::Sender::new(Story::default()) }
    }

    pub fn start_text(&self) {
        self.change(|story| story.finished_text = true);
    }

    pub fn write(&self, more: &str) {
        if !more.is_empty() {
            self.change(|story| story.write(more));
        }
    }

    pub fn start_tool(&self, call: &str, tool: &str, detail: Option<String>) {
        self.change(|story| {
            let id = story.next_id();
            story.calls.insert(call.to_owned(), id);
            let (tool, status) = (tool.to_owned(), ToolStatus::Running);
            story.activity.entries.push(ActivityEntry::Tool { id, tool, detail, status });
        });
    }

    pub fn finish_tool(&self, call: &str, succeeded: bool) {
        self.change(|story| story.finish(call, succeeded));
    }

    pub fn follow(&self) -> Following {
        Following(self.story.subscribe())
    }

    fn change(&self, edit: impl FnOnce(&mut Story)) {
        if self.watched {
            self.story.send_modify(edit);
        }
    }
}

impl Story {
    fn next_id(&mut self) -> u32 {
        self.told += 1;
        self.told
    }

    fn write(&mut self, more: &str) {
        let continues = !std::mem::take(&mut self.finished_text);

        match self.activity.entries.last_mut() {
            Some(ActivityEntry::Text { text, .. }) if continues => {
                if text.len() < LONGEST_TEXT {
                    text.push_str(more);
                }
            }
            _ => {
                let id = self.next_id();
                self.activity.entries.push(ActivityEntry::Text { id, text: more.to_owned() });
            }
        }
    }

    fn finish(&mut self, call: &str, succeeded: bool) {
        let Some(finished) = self.calls.remove(call) else {
            return;
        };

        for entry in self.activity.entries.iter_mut().rev() {
            if let ActivityEntry::Tool { id, status, .. } = entry
                && *id == finished
            {
                *status = if succeeded { ToolStatus::Done } else { ToolStatus::Failed };
                return;
            }
        }
    }
}

pub struct Following(watch::Receiver<Story>);

impl Following {
    pub async fn next(&mut self) -> Option<TurnActivity> {
        self.0.changed().await.ok()?;
        Some(self.0.borrow_and_update().activity.clone().bounded())
    }
}

pub fn detail(arguments: &Value) -> Option<String> {
    let telling = TELLING.iter().find_map(|name| arguments.get(name)?.as_str())?;
    let line = telling.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}
