pub mod access;
pub mod bot;
mod bot_message;
pub mod bot_skill;
mod bot_turn;
pub mod connection;
pub mod control;
mod failed_hooks;
mod health;
pub mod identity;
pub mod message;
mod message_file;
mod model;
mod notice;
mod settings;
pub mod status;
pub mod subscription;
pub mod subscription_matcher;
mod system;
pub mod task;
pub mod team;
pub mod team_thread;
pub mod template;
mod turn_history;
mod turn_input;
mod turn_runner;
mod turn_steering;
mod visibility;

pub use bot_turn::{BotTurnService, SessionError, TurnError, TurnRequest};
pub use failed_hooks::FailedHookService;
pub use health::{CheckStatus, HealthReport, HealthService};
pub use model::ModelService;
pub use notice::NoticeService;
pub use settings::SettingsService;
pub use system::{PartDetail, SystemService};
pub use turn_history::TurnHistoryService;
pub use turn_input::TurnInputService;
pub use turn_runner::TurnRunner;
pub use turn_steering::{RunningTurn, TurnSteeringService};
pub use visibility::VisibilityService;

use tanuki::context::Context;
use tanuki::event::EventSink;
use tanuki::scope::Scope;

fn open_scope(context: &Context, events: &EventSink) -> Scope {
    Scope::with(context.container.clone(), events.db().clone(), events.cause().cloned())
}

fn quoted<T: AsRef<str>>(names: &[T]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("'{}'", name.as_ref())).collect();
    format!("[{}]", names.join(", "))
}
