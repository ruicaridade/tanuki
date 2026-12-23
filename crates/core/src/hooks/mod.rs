mod bots;
mod subscriptions;

use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner};
use tanuki::plugin::PluginRegistry;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    vec![Arc::new(bots::BotHooks)]
}

pub fn sources(plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    vec![Arc::new(subscriptions::SubscriptionHooks::new(plugins.clone()))]
}
