mod notices;
mod turns;

use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner};
use tanuki::plugin::PluginRegistry;

use crate::hooks::notices::NoticeHooks;
use crate::hooks::turns::TurnHooks;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    vec![Arc::new(TurnHooks), Arc::new(NoticeHooks)]
}

pub fn sources(_plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    Vec::new()
}
