extern crate self as tanuki;

pub mod avatars;
pub mod chat;
pub mod checkpoints;
pub mod clock;
pub mod context;
pub mod db;
pub mod error;
pub mod event;
pub mod events;
pub mod failures;
pub mod hooks;
pub mod http;
pub mod memory;
pub mod models;
pub mod plugin;
pub mod prompts;
pub mod queries;
pub mod quota;
pub mod schema;
pub mod scope;
pub mod secrets;
pub mod services;
pub mod settings;
pub mod skills;
pub mod tokens;
pub mod tool;
pub mod tracing;
pub mod transfers;
pub mod turn;

pub use async_trait::async_trait;
pub use error::{Error, Result};
pub use tanuki_protocol as protocol;
pub use {axum, bytes, garde, inventory, regex, schemars, serde, serde_json, sqlx, strum, utoipa, uuid};

pub mod prelude {
    pub use std::sync::Arc;

    pub use async_trait::async_trait;
    pub use sqlx::migrate::Migrator;
    pub use uuid::Uuid;

    pub use crate::context::Context;
    pub use crate::db::Db;
    pub use crate::error::{Error, Failure, Result};
    pub use crate::event::{Emit, Event, EventSink, Kind, Occurrence, On, event};
    pub use crate::events::*;
    pub use crate::hooks::{HookContext, Schedule, hooks};
    pub use crate::models::{Bot, User};
    pub use crate::plugin::*;
    pub use crate::schema::access::BotAccessLevel;
    pub use crate::schema::permission::ToolPermission;
    pub use crate::schema::schema;
    pub use crate::scope::{Dep, Scope, Service, provider};
    pub use crate::tool::{DeclaredTools, ToolContext, tools};
}
