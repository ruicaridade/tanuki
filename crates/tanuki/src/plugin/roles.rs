use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::Request;
use axum::http::request::Parts;
use axum::response::Response;
use secrecy::SecretString;
use url::Url;
use uuid::Uuid;

use crate::context::Context;
use crate::error::Result;
use crate::event::Occurrence;
use crate::hooks::{HookSource, Owner};
use crate::http::Router;
use crate::models::Bot;
use crate::plugin::{
    AnswersPeople, Channels, ConnectedPlugin, DashboardFrontend, DashboardRoutes, HealthSource, Plugin,
    WorkflowAction,
};
use crate::protocol::{HarnessResult, IsolationPolicy, ModelChoice};
use crate::schema::access::TurnInitiator;
use crate::schema::identity::VerifiedIdentity;
use crate::schema::skill::SkillGroup;
use crate::schema::subscription::SubscriptionCreate;
use crate::schema::turn::TurnInput;
use crate::schema::workflow::WorkflowCodePolicy;
use crate::scope::Scope;
use crate::services::{Commands, Computer};
use crate::turn::HarnessTurn;

macro_rules! roles {
    ($($method:ident -> $role:ident),* $(,)?) => {
        pub trait Roles {
            fn crate_name(&self) -> &'static str;

            $(
                fn $method(&self) -> Option<&dyn $role> {
                    None
                }
            )*
        }
    };
}

roles! {
    event_source -> EventSource,
    turn_source -> TurnSource,
    observer -> Observer,
    skill_provider -> SkillProvider,
    router_host -> RouterHost,
    identity_source -> IdentitySource,
    sandbox -> Sandbox,
    computers -> Computers,
    runtime -> Runtime,
    hook_source -> HookSource,
    dashboard_routes -> DashboardRoutes,
    dashboard_frontend -> DashboardFrontend,
    workflow_action -> WorkflowAction,
    integration -> ConnectedPlugin,
    reply_channel -> AnswersPeople,
    channels -> Channels,
    health_source -> HealthSource,
}

pub struct Ingress {
    pub response: Response,
    pub events: Vec<Occurrence>,
}

#[async_trait]
pub trait EventSource: Send + Sync {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress>;
}

#[async_trait]
pub trait TurnSource: Send + Sync {
    fn show_instructions_to_editors(&self) -> bool {
        false
    }

    fn internal(&self) -> bool {
        false
    }

    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>>;

    async fn initiator(&self, scope: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>>;
}

#[async_trait]
pub trait Observer: Send + Sync {
    fn offers_signal(&self, _event_type: &str) -> bool {
        false
    }

    fn supports_external_delivery(&self) -> bool {
        false
    }

    async fn related_event(
        &self,
        _scope: &Scope,
        _event: &Occurrence,
        _bot: &Bot,
    ) -> Result<Option<Occurrence>> {
        Ok(None)
    }

    async fn refuses(&self, scope: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>>;
}

#[async_trait]
pub trait SkillProvider: Send + Sync {
    async fn skill_groups(&self, scope: &Scope, bot: &Bot) -> Result<Vec<SkillGroup>>;
}

pub trait RouterHost: Send + Sync {
    fn collect_routes(&self, plugins: &[Arc<dyn Plugin>]) -> Router;

    fn approvals_path(&self, _bot: &str) -> Option<String> {
        None
    }

    fn bot_tab_path(&self, _bot: &str, _plugin: &str) -> Option<String> {
        None
    }
}

#[async_trait]
pub trait IdentitySource: Send + Sync {
    fn browser_sign_in(&self) -> Option<&'static str> {
        None
    }

    async fn browser_addresses(&self, _scope: &Scope) -> Result<Vec<Url>> {
        Ok(Vec::new())
    }

    async fn identify(&self, scope: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>>;
}

#[async_trait]
pub trait Sandbox: Send + Sync {
    fn workflow_code(&self) -> Option<WorkflowCodePolicy> {
        None
    }

    async fn workflow_workspace(&self, scope: &Scope) -> Result<Box<dyn Commands>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComputerUse {
    pub bot_id: Uuid,
    pub turn_id: Uuid,
    pub policy: IsolationPolicy,
}

pub trait Computers: Send + Sync {
    fn open(&self, context: &Arc<Context>, wanted: ComputerUse) -> Arc<dyn Computer>;
}

#[async_trait]
pub trait Runtime: Owner {
    fn session_format(&self) -> Option<&'static str> {
        None
    }

    fn minimum(&self) -> IsolationPolicy {
        IsolationPolicy::default()
    }

    fn worker_tokens(&self) -> Vec<SecretString> {
        Vec::new()
    }

    fn models(&self) -> Vec<ModelChoice> {
        Vec::new()
    }

    fn allows_offer(&self, _pool: &str, _model: &str) -> bool {
        false
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult>;

    async fn drain(&self) -> Result {
        Ok(())
    }
}
