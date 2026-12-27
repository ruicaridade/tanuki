use chrono::{DateTime, Utc};
use tanuki::models::TeamTask;
use tanuki::prelude::*;
use tanuki::protocol::{ActivityEntry, TurnActivity};
use tanuki::services::TurnReply;

use crate::events::{ThreadCreated, ThreadStatusChanged, ThreadUpdated};
use crate::marker::without_marker;
use crate::schema::{
    ChatMessageListItem, ChatReplyListItem, PreviousThreadListItem, TeammateTaskListItem, ThreadStatus,
    ThreadSummary,
};

pub struct Place {
    pub bot_id: Uuid,
    pub team_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
}

pub struct ChatThread {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub team_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub title: Option<String>,
    pub status: ThreadStatus,
    pub last_message_id: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub session_id: Uuid,
    pub session_started_at: DateTime<Utc>,
}

impl ChatThread {
    pub fn audience(&self) -> MessageAudience {
        match self.user_id {
            Some(_) => MessageAudience::Private,
            None => MessageAudience::Shared,
        }
    }

    pub fn created(&self, user_id: Uuid) -> ThreadCreated {
        ThreadCreated { user_id, bot_id: self.bot_id, thread_id: self.id }
    }

    pub fn updated(&self, user_id: Uuid) -> ThreadUpdated {
        ThreadUpdated { user_id, bot_id: self.bot_id, thread_id: self.id }
    }

    pub fn status_changed(&self, user_id: Uuid) -> ThreadStatusChanged {
        ThreadStatusChanged {
            user_id,
            bot_id: self.bot_id,
            thread_id: self.id,
            status: self.status,
            archived: false,
        }
    }

    pub fn summary(self) -> ThreadSummary {
        ThreadSummary {
            id: self.id,
            status: self.status,
            session_id: self.session_id,
            updated_at: self.updated_at,
        }
    }

    pub fn previous(self) -> PreviousThreadListItem {
        PreviousThreadListItem {
            id: self.id,
            title: self.title.unwrap_or_default(),
            last_message_id: self.last_message_id,
            updated_at: self.updated_at,
        }
    }
}

pub struct ThreadMessage {
    pub id: Uuid,
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub person: Option<String>,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
    pub outcome: Option<String>,
    pub failure: Option<String>,
    pub stopped: bool,
    pub answered_by: Option<Uuid>,
}

impl ThreadMessage {
    pub fn is_completed(&self) -> bool {
        self.outcome.as_deref() == Some(BotTurnCompleted::NAME)
    }

    pub fn list_item(
        self,
        replies: Vec<TurnReply>,
        activity: Option<TurnActivity>,
        tasks: Vec<TeamTask>,
    ) -> ChatMessageListItem {
        ChatMessageListItem {
            id: self.id,
            session_id: self.session_id,
            user_id: self.user_id,
            person: self.person,
            occurred_at: self.occurred_at,
            text: self.text,
            outcome: self.outcome,
            failure: self.failure,
            replies: replies.into_iter().map(readable).filter(|reply| !reply.text.is_empty()).collect(),
            stopped: self.stopped,
            answered_by: self.answered_by,
            activity: activity.map(tools_used).filter(|entries| !entries.is_empty()),
            tasks: tasks.into_iter().map(shown).collect(),
        }
    }
}

fn readable(reply: TurnReply) -> ChatReplyListItem {
    ChatReplyListItem { id: reply.id, occurred_at: reply.occurred_at, text: without_marker(&reply.text) }
}

fn tools_used(activity: TurnActivity) -> Vec<ActivityEntry> {
    let entries = activity.entries.into_iter();
    entries.filter(|entry| matches!(entry, ActivityEntry::Tool { .. })).collect()
}

fn shown(task: TeamTask) -> TeammateTaskListItem {
    TeammateTaskListItem {
        id: task.id,
        bot: task.bot,
        bot_display_name: task.bot_display_name,
        text: task.text,
        status: task.status,
        result: task.result,
        awaiting_approval: task.awaiting_approval,
    }
}
