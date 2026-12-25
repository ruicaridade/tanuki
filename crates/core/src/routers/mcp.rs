use std::sync::Arc;

use secrecy::ExposeSecret;
use serde_json::Value;
use subtle::ConstantTimeEq;
use tanuki::axum::extract::FromRequestParts;
use tanuki::axum::http::request::Parts;
use tanuki::axum::response::{IntoResponse, Response};
use tanuki::checkpoints::Journal;
use tanuki::context::Context;
use tanuki::error::Failure;
use tanuki::event::{Emit, Event};
use tanuki::events::{McpCallCompleted, McpCallReceived};
use tanuki::http::{ErrorDetail, HeaderMap, Json, OpenApiRouter, RequestError, StatusCode, header, routes};
use tanuki::memory::private_memory_actor;
use tanuki::models::{Bot, User};
use tanuki::quota::PersonQuota;
use tanuki::schema::mcp::{McpGrant, McpRequest, McpResponse};
use tanuki::scope::Scope;
use tanuki::services::{Access, Bots, ConnectionResolver};
use tanuki::tool::{Participants, ToolContext};
use tanuki::{Error, Result};

use crate::mcp::{ToolLimit, Toolbox, TurnToolServer, handshake, unknown_tool};
use crate::queries::{checkpoint as checkpoints, control as controls, user as users};
use crate::telemetry::API;
use crate::tools::{OpenedPlugins, TurnTools};

#[derive(Debug, thiserror::Error)]
enum McpAccessError {
    #[error("this request carries no credentials Tanuki recognises")]
    Unauthenticated,
    #[error("this credential can't use MCP here")]
    Denied,
}

impl Failure for McpAccessError {
    fn name(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "McpUnauthenticatedError",
            Self::Denied => "McpAccessDeniedError",
        }
    }

    fn status(&self) -> Option<StatusCode> {
        Some(match self {
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::Denied => StatusCode::FORBIDDEN,
        })
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Unauthenticated => vec![("www-authenticate", "Bearer".to_owned())],
            Self::Denied => Vec::new(),
        }
    }
}

struct McpCaller {
    user: User,
    bot: Arc<Bot>,
    limit: ToolLimit,
}

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(mcp))
}

#[utoipa::path(
    post,
    path = "/mcp",
    request_body = McpRequest,
    responses(
        (status = OK, body = McpResponse),
        (status = ACCEPTED),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn mcp(caller: McpCaller, scope: Scope, Json(request): Json<McpRequest>) -> Result<Response> {
    if request.id.is_none() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }

    if let Some(ready) = handshake(&request)? {
        return Ok(Json(ready).into_response());
    }

    let response = match request.method.as_str() {
        "tools/call" => caller.call(&scope, &request).await?,
        _ => caller.describe(&scope, &request).await?,
    };

    scope.db().commit().await?;
    Ok(Json(response).into_response())
}

impl<S: Send + Sync> FromRequestParts<S> for McpCaller {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let scope = Scope::from_request_parts(parts, state).await?;
        let context = scope.get::<Context>().await?;
        let grant = recognise(&parts.headers, &context.settings.mcp_grants)?;
        scope.get::<PersonQuota>().await?.spend(grant.user_id).await?;

        let user = users::find_user(scope.db(), grant.user_id).await?.ok_or(RequestError::Unauthenticated)?;
        let bot = scope.get::<dyn Bots>().await?.get(&grant.bot).await?;
        let level = scope.get::<dyn Access>().await?.level(&bot, Some(user.id)).await?;
        let paused = controls::find_control(scope.db(), bot.id).await?.is_some_and(|control| control.paused);

        match level {
            Some(level) if !paused => {
                let limit = ToolLimit::Named { tools: grant.tools.clone(), level };
                Ok(Self { user, bot: Arc::new(bot), limit })
            }
            _ => Err(McpAccessError::Denied.into()),
        }
    }
}

fn recognise<'a>(headers: &HeaderMap, grants: &'a [McpGrant]) -> Result<&'a McpGrant> {
    if headers.contains_key(header::ORIGIN) {
        return Err(McpAccessError::Denied.into());
    }

    let given = headers.get(header::AUTHORIZATION).map(|value| value.as_bytes()).unwrap_or_default();
    let matching: Vec<_> = grants
        .iter()
        .filter(|grant| {
            let expected = format!("Bearer {}", grant.token.expose_secret());
            expected.as_bytes().ct_eq(given).into()
        })
        .collect();

    match matching.as_slice() {
        [grant] => Ok(grant),
        _ => Err(McpAccessError::Unauthenticated.into()),
    }
}

impl McpCaller {
    async fn describe(self, scope: &Scope, request: &McpRequest) -> Result<McpResponse> {
        let (toolbox, mut opened) = self.open(scope).await?;
        let described = toolbox.describe(request);
        opened.release().await;
        described
    }

    async fn call(self, scope: &Scope, request: &McpRequest) -> Result<McpResponse> {
        let Some(name) = request.params.get("name").and_then(Value::as_str) else {
            return Ok(unknown_tool(request));
        };
        let (user_id, bot_id) = (self.user.id, self.bot.id);
        let received = McpCallReceived { user_id, bot_id, tool: name.to_owned() }.into_occurrence();
        let request_id = received.id();
        let caused = Scope::with(scope.container().clone(), scope.db().clone(), Some(received.clone()));
        let (toolbox, mut opened) = self.open(&caused).await?;

        let answered = async {
            if toolbox.find(name).is_none() {
                return Ok(unknown_tool(request));
            }

            scope.events().emit(received).await?;
            let journal = Arc::new(Journal::load(scope.db().clone(), request_id).await?);
            let server = TurnToolServer { toolbox, journal, control: None };
            let response = server.call(request).await?;

            checkpoints::delete_checkpoints(scope.db(), request_id).await?;
            let completed = McpCallCompleted { user_id, bot_id, request_id, failed: failed(&response) };
            caused.events().emit(completed.draft()).await?;
            Ok(response)
        };

        let answered = answered.await;
        opened.release().await;
        answered
    }

    async fn open(self, scope: &Scope) -> Result<(Toolbox, OpenedPlugins)> {
        let connected = scope.get::<dyn ConnectionResolver>().await?.unsealed(&self.bot).await?;
        let actor_id = self.user.actor_id();
        let context = ToolContext {
            session_id: format!("mcp:{}:{}", self.bot.id, self.user.id),
            memory_actor_id: private_memory_actor(&[API, &actor_id]),
            actor_id,
            initiator_user_id: Some(self.user.id),
            participants: Participants::new(Some(self.user.id)),
            origin: None,
            origin_plugin: None,
            connected: Arc::new(connected.keys().cloned().collect()),
            events: scope.events().clone(),
            workspace: None,
            operation_id: None,
            workflow_id: None,
            bot: self.bot,
        };

        scope.get::<TurnTools>().await?.open(context, connected, Some(self.limit)).await
    }
}

fn failed(response: &McpResponse) -> bool {
    let refused = response.result.as_ref().and_then(|result| result.get("isError"));
    response.error.is_some() || refused == Some(&Value::Bool(true))
}
