mod bots;
mod notices;
mod retention;
mod subscriptions;
mod turns;

use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner, Schedule};
use tanuki::plugin::PluginRegistry;

use crate::hooks::bots::BotHooks;
use crate::hooks::notices::NoticeHooks;
use crate::hooks::retention::RetentionHooks;
use crate::hooks::subscriptions::SubscriptionHooks;
use crate::hooks::turns::TurnHooks;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    vec![Arc::new(BotHooks), Arc::new(TurnHooks), Arc::new(NoticeHooks), Arc::new(RetentionHooks)]
}

pub fn schedules() -> Vec<Schedule> {
    vec![RetentionHooks::schedule()]
}

pub fn sources(plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    vec![Arc::new(SubscriptionHooks::new(plugins.clone()))]
}
