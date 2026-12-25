use std::sync::Arc;

use sqlx::PgPool;

use crate::plugin::PluginRegistry;
use crate::scope::Container;
use crate::services::Scheduler;
use crate::settings::Settings;
use crate::skills::GlobalSkills;

pub struct Context {
    pub version: String,
    pub settings: Settings,
    pub registry: Arc<PluginRegistry>,
    pub skills: GlobalSkills,
    pub scheduler: Arc<dyn Scheduler>,
    pub container: Arc<Container>,
}

impl Context {
    pub fn pool(&self) -> &PgPool {
        self.container.pool()
    }
}
