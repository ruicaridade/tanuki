use chrono::{DateTime, Utc};
use tanuki::prelude::*;

use crate::schema::{
    FactDetail, MemoryListItem, ReactionDetail, Speaker, TranscriptMatch, TranscriptMessage, TranscriptRole,
};

pub struct Message {
    pub id: Uuid,
    pub session_id: String,
    pub position: i32,
    pub role: TranscriptRole,
    pub said_by: Option<Speaker>,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

impl Message {
    pub fn list_item(self) -> MemoryListItem {
        MemoryListItem {
            id: self.id,
            conversation_id: self.session_id,
            position: self.position,
            role: self.role,
            text: self.text,
            occurred_at: self.created_at,
        }
    }

    pub fn transcribed(self, reactions: Vec<ReactionDetail>) -> TranscriptMessage {
        TranscriptMessage {
            position: self.position,
            role: self.role,
            said_by: self.said_by,
            occurred_at: self.created_at,
            text: self.text,
            reactions,
        }
    }

    pub fn matched(self, reactions: Vec<ReactionDetail>) -> TranscriptMatch {
        TranscriptMatch {
            conversation_id: self.session_id,
            position: self.position,
            role: self.role,
            said_by: self.said_by,
            occurred_at: self.created_at,
            excerpt: self.text,
            reactions,
        }
    }
}

pub struct TeamEntry {
    pub team_id: Uuid,
    pub bot_id: Uuid,
    pub asked: String,
    pub answered: String,
    pub created_at: DateTime<Utc>,
}

pub struct Reaction {
    pub message_id: Uuid,
    pub actor_id: String,
    pub emoji: String,
    pub added: bool,
    pub occurred_at: DateTime<Utc>,
}

impl Reaction {
    pub fn detail(self) -> ReactionDetail {
        ReactionDetail {
            actor_id: self.actor_id,
            emoji: self.emoji,
            added: self.added,
            occurred_at: self.occurred_at,
        }
    }
}

pub struct Fact {
    pub id: Uuid,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

impl Fact {
    pub fn detail(self) -> FactDetail {
        FactDetail { id: self.id, text: self.text, learned_at: self.created_at }
    }
}
