mod bots;
mod notices;
mod retention;
mod subscriptions;
mod tasks;
mod turns;
mod visibility;

use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner, Schedule};
use tanuki::plugin::PluginRegistry;

use crate::hooks::bots::BotHooks;
use crate::hooks::notices::NoticeHooks;
use crate::hooks::retention::RetentionHooks;
use crate::hooks::subscriptions::SubscriptionHooks;
use crate::hooks::tasks::TaskHooks;
use crate::hooks::turns::TurnHooks;
use crate::hooks::visibility::VisibilityHooks;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    vec![
        Arc::new(BotHooks),
        Arc::new(TurnHooks),
        Arc::new(TaskHooks),
        Arc::new(NoticeHooks),
        Arc::new(RetentionHooks),
        Arc::new(VisibilityHooks),
    ]
}

pub fn schedules() -> Vec<Schedule> {
    vec![RetentionHooks::schedule()]
}

pub fn sources(plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    vec![Arc::new(SubscriptionHooks::new(plugins.clone()))]
}
