mod bots;
mod notices;
mod subscriptions;
mod turns;

use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner};
use tanuki::plugin::PluginRegistry;

use crate::hooks::bots::BotHooks;
use crate::hooks::notices::NoticeHooks;
use crate::hooks::subscriptions::SubscriptionHooks;
use crate::hooks::turns::TurnHooks;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    vec![Arc::new(BotHooks), Arc::new(TurnHooks), Arc::new(NoticeHooks)]
}

pub fn sources(plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    vec![Arc::new(SubscriptionHooks::new(plugins.clone()))]
}
