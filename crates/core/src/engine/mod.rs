use std::time::Duration;

pub mod capacity;
pub mod execution;
pub mod registry;
pub mod scheduler;
pub mod shutdown;
pub mod store;

pub use capacity::Capacity;
pub use execution::Execution;
pub use registry::HookRegistry;
pub use scheduler::CronScheduler;
pub use shutdown::Shutdown;
pub use store::EventStore;

pub const WAIT_LIMIT: Duration = Duration::from_secs(60 * 60);

pub const APPLICATION: &str = "tanuki";
pub const DURABLE_SCHEMA: &str = "dbos";

pub const RUN_HOOK: &str = "tanuki.react.v2";
pub const FIRE: &str = "tanuki.fire";

pub const PARALLEL: &str = "tanuki";
pub const SERIAL: &str = "tanuki-serial";
pub const MATCHES: &str = "tanuki-matches";

pub fn workflow_id(delivery: impl std::fmt::Display, hook: &str) -> String {
    format!("{delivery}:{hook}")
}
