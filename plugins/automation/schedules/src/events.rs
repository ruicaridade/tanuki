use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use tanuki::clock::iso_format;
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::schema::subscription::SubscriptionCreate;

use crate::schema::SCHEDULE_PREFIX;

#[event("schedules.verification.requested", is(BotEvent), starts_workflows = false)]
pub struct TimerReviewRequested {
    pub bot_id: Uuid,
    pub draft_id: Uuid,
    pub user_id: Uuid,
    pub subscription: SubscriptionCreate,
}

#[event("schedules.wake.requested")]
pub struct WakeRequested {
    pub subscription_id: Uuid,
    pub at: DateTime<Utc>,
}

#[event("schedules.trigger.fired", is(Conversational, TimedTrigger), background)]
pub struct ScheduleTriggered {
    pub subscription_ids: BTreeSet<Uuid>,
    pub cron: Option<String>,
    #[serde(default)]
    pub run_at: Option<String>,
    pub timezone: String,
    pub at: DateTime<Utc>,
    pub manual: bool,
    #[serde(default)]
    pub direct: bool,
}

pub fn trigger_key(subscription_id: Uuid, at: DateTime<Utc>) -> String {
    format!("{}:{subscription_id}:{}", ScheduleTriggered::NAME, iso_format(&at))
}

impl Conversational for ScheduleTriggered {
    fn conversation_key(&self) -> String {
        let subscription = self.subscription_ids.first().copied().unwrap_or_default();
        format!("{SCHEDULE_PREFIX}{subscription}")
    }

    fn actor_id(&self) -> String {
        self.conversation_key()
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&[&self.conversation_key()])
    }

    fn starts_turn(&self) -> bool {
        !self.direct
    }
}

impl TimedTrigger for ScheduleTriggered {
    fn cron(&self) -> Option<&str> {
        self.cron.as_deref()
    }

    fn run_at(&self) -> Option<&str> {
        self.run_at.as_deref()
    }

    fn timezone(&self) -> &str {
        &self.timezone
    }

    fn at(&self) -> DateTime<Utc> {
        self.at
    }

    fn manual(&self) -> bool {
        self.manual
    }

    fn direct(&self) -> bool {
        self.direct
    }
}
