use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::error::Result;
use crate::event::On;
use crate::events::Turn;
use crate::schema::connection::BotConnectionVersion;
use crate::schema::workflow::WorkflowResult;

pub trait BotEvent: Send + Sync {
    fn bot_id(&self) -> Uuid;
}

pub trait WaitEnded: Send + Sync {
    fn workflow_id(&self) -> &str;

    fn topic(&self) -> String;
}

pub trait PersonalEvent: Send + Sync {
    fn user_id(&self) -> Uuid;
}

pub trait WriteRequested: Send + Sync {
    fn binding(&self) -> &BotConnectionVersion;
}

pub trait Conversational: Send + Sync {
    fn conversation_key(&self) -> String;

    fn actor_id(&self) -> String;

    fn memory_actor_id(&self) -> String;

    fn author_bot_id(&self) -> Option<Uuid> {
        None
    }

    fn starts_turn(&self) -> bool {
        true
    }
}

pub trait VisibilityNarrowed: Send + Sync {
    fn conversation_prefix(&self) -> String;

    fn memory_actor_id(&self) -> String;
}

pub trait ReplyReaction: BotEvent {
    fn request_id(&self) -> Uuid;

    fn actor_id(&self) -> &str;

    fn emoji(&self) -> &str;

    fn added(&self) -> bool;
}

pub trait TurnEvent: BotEvent {
    fn turn(&self) -> &Turn;
}

pub trait TimedTrigger: Send + Sync {
    fn cron(&self) -> Option<&str>;

    fn run_at(&self) -> Option<&str>;

    fn timezone(&self) -> &str;

    fn at(&self) -> DateTime<Utc>;

    fn manual(&self) -> bool;

    fn direct(&self) -> bool;
}

impl On<dyn TimedTrigger> {
    pub fn subscription_id(&self) -> Option<Uuid> {
        self.envelope().subscriptions.as_ref()?.first().copied()
    }
}

pub trait WorkflowReceipt: BotEvent {
    fn workflow_result(&self) -> Result<WorkflowResult>;
}

pub trait WorkflowSignal: BotEvent {
    fn message(&self) -> &str;

    fn signalled_by(&self) -> &BotConnectionVersion;
}
