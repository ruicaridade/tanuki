use std::sync::Arc;

use tanuki::hooks::{HookSource, Owner};
use tanuki::plugin::PluginRegistry;

pub fn owners() -> Vec<Arc<dyn Owner>> {
    Vec::new()
}

pub fn sources(_plugins: &Arc<PluginRegistry>) -> Vec<Arc<dyn HookSource>> {
    Vec::new()
}
