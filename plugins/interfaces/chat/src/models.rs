use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::{ActivityEntry, TurnActivity};

use crate::events::{ThreadCreated, ThreadStatusChanged, ThreadUpdated};
use crate::marker::without_marker;
use crate::schema::{ChatMessageListItem, ThreadListItem, ThreadStatus};

pub struct ChatThread {
    pub id: Uuid,
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub title: String,
    pub archived: bool,
    pub status: ThreadStatus,
    pub awaiting_approval: bool,
    pub last_message_id: Uuid,
    pub updated_at: DateTime<Utc>,
}

impl ChatThread {
    pub fn created(&self) -> ThreadCreated {
        ThreadCreated { user_id: self.user_id, bot_id: self.bot_id, thread_id: self.id }
    }

    pub fn updated(&self) -> ThreadUpdated {
        ThreadUpdated { user_id: self.user_id, bot_id: self.bot_id, thread_id: self.id }
    }

    pub fn status_changed(&self) -> ThreadStatusChanged {
        ThreadStatusChanged {
            user_id: self.user_id,
            bot_id: self.bot_id,
            thread_id: self.id,
            status: self.status,
            archived: self.archived,
        }
    }

    pub fn list_item(self) -> ThreadListItem {
        ThreadListItem {
            id: self.id,
            bot_id: self.bot_id,
            title: self.title,
            archived: self.archived,
            status: self.status,
            awaiting_approval: self.awaiting_approval,
            last_message_id: self.last_message_id,
            updated_at: self.updated_at,
        }
    }
}

pub struct ThreadMessage {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
    pub outcome: Option<String>,
    pub replies: Option<Vec<String>>,
    pub stopped: bool,
}

impl ThreadMessage {
    pub fn list_item(self, activity: Option<TurnActivity>) -> ChatMessageListItem {
        ChatMessageListItem {
            id: self.id,
            occurred_at: self.occurred_at,
            text: self.text,
            outcome: self.outcome,
            reply: self.replies.map(joined),
            stopped: self.stopped,
            activity: activity.map(|activity| activity.entries.into_iter().map(readable).collect()),
        }
    }
}

fn joined(replies: Vec<String>) -> String {
    let said = replies.iter().map(|reply| without_marker(reply)).filter(|reply| !reply.is_empty());
    said.collect::<Vec<_>>().join("\n\n")
}

fn readable(entry: ActivityEntry) -> ActivityEntry {
    match entry {
        ActivityEntry::Text { id, text } => ActivityEntry::Text { id, text: without_marker(&text) },
        tool @ ActivityEntry::Tool { .. } => tool,
    }
}
