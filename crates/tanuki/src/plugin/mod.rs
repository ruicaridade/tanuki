mod catalog;
pub mod channels;
mod dashboard;
pub mod integration;
mod registry;
pub mod replies;
mod roles;
pub mod workflow;

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use futures::future::BoxFuture;
use sqlx::migrate::Migrator;

use crate::context::Context;
use crate::db::Db;
use crate::error::{Failure, Result};
use crate::event::Kind;
use crate::events::BotTurnRequested;
use crate::hooks::{Owner, Schedule};
use crate::http::OpenApiRouter;
use crate::schema::permission::ToolPermission;
use crate::scope::Scope;
use crate::tool::{ToolContext, ToolSpec};

pub use crate::protocol::{ModelChoice, ThinkingLevel};
pub use catalog::{CatalogEntry, ModelCatalog, ModelOffer};
pub use channels::{Channel, Channels, FilePosting, OpenedChannel, Posting};
pub use dashboard::{DashboardAssets, DashboardFrontend, DashboardRoutes};
pub use integration::{ActiveConnection, ConnectedPlugin, Integration, IntegrationAction, NoSettings};
pub use registry::PluginRegistry;
pub use replies::{AnswersPeople, Replies, ReplyChannel};
pub use roles::{
    ComputerUse, Computers, EventSource, IdentitySource, Ingress, Observer, Roles, RouterHost, Runtime,
    Sandbox, SkillProvider, TurnSource,
};
pub use tanuki_macros::plugin;
pub use workflow::{ActionInfo, WorkflowAction};

pub use crate::hooks::HookSource;
pub use crate::skills::SkillDirectory;
pub use crate::turn::PluginTurn;

#[derive(Debug, thiserror::Error, Failure)]
pub enum PluginError {
    #[error("{0}")]
    #[failure(permanent, name = "PluginRegistrationError")]
    Registration(String),
    #[error("no plugin named {name:?} receives events")]
    #[failure(status = NOT_FOUND, name = "PluginNotFoundError")]
    NotFound { name: String },
}

impl PluginError {
    pub fn registration(reason: impl Into<String>) -> Self {
        Self::Registration(reason.into())
    }
}

pub struct Starting {
    pub context: Arc<Context>,
    stopping: Vec<BoxFuture<'static, Result>>,
}

impl Starting {
    pub fn new(context: Arc<Context>) -> Self {
        Self { context, stopping: Vec::new() }
    }

    pub fn supply<T: ?Sized + Send + Sync + 'static>(&self, value: Arc<T>) {
        self.context.container.supply(value);
    }

    pub fn on_stop(&mut self, stop: impl Future<Output = Result> + Send + 'static) {
        self.stopping.push(Box::pin(stop));
    }

    pub async fn stop(mut self) {
        while let Some(stop) = self.stopping.pop() {
            if let Err(error) = stop.await {
                crate::tracing::warn!(?error, "a plugin didn't stop cleanly");
            }
        }
    }
}

#[async_trait]
pub trait Plugin: Owner + Roles {
    fn permissions(&self) -> Vec<ToolPermission> {
        Vec::new()
    }

    fn open_permission(&self, _name: &str) -> Option<ToolPermission> {
        None
    }

    fn bot_tools(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    fn skills(&self) -> Vec<SkillDirectory> {
        Vec::new()
    }

    fn schema_name(&self) -> &str {
        self.name()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        None
    }

    fn handles(&self) -> Vec<&'static Kind> {
        Vec::new()
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        Vec::new()
    }

    fn schedules(&self) -> Vec<Schedule> {
        Vec::new()
    }

    async fn load_schedules(&self, _db: &Db) -> Result<Vec<Schedule>> {
        Ok(Vec::new())
    }

    fn routes(&self) -> OpenApiRouter {
        OpenApiRouter::new()
    }

    async fn start(&self, _starting: &mut Starting) -> Result {
        Ok(())
    }

    async fn turn(&self, _scope: &Scope, _context: &ToolContext) -> Result<PluginTurn> {
        Ok(PluginTurn::default())
    }

    async fn reads_answer(&self, _scope: &Scope, _request: &BotTurnRequested) -> Result<bool> {
        Ok(false)
    }
}

pub trait Load: Sized {
    fn load() -> Result<Self>;
}

impl<T: Default> Load for T {
    fn load() -> Result<Self> {
        Ok(Self::default())
    }
}

pub struct Discovered {
    pub name: &'static str,
    pub built_in: bool,
    pub load: fn() -> Result<Arc<dyn Plugin>>,
}

inventory::collect!(Discovered);

pub fn linked() -> BTreeSet<&'static str> {
    inventory::iter::<Discovered>().map(|found| found.name).collect()
}

pub fn optional() -> BTreeSet<&'static str> {
    inventory::iter::<Discovered>().filter(|found| !found.built_in).map(|found| found.name).collect()
}

pub fn load(names: &[String]) -> Result<Vec<Arc<dyn Plugin>>> {
    names
        .iter()
        .map(|name| {
            let mut offered = inventory::iter::<Discovered>().filter(|found| found.name == name);
            let found = offered.next().ok_or_else(|| {
                PluginError::registration(format!("this program has no plugin named {name:?}"))
            })?;

            if offered.next().is_some() {
                return Err(PluginError::registration(format!("two plugins are named {name:?}")).into());
            }

            (found.load)()
        })
        .collect()
}
