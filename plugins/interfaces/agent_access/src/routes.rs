use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::response::Response;
use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, RequestError, StatusCode, header, routes};
use tanuki::prelude::*;
use tanuki::quota::PersonQuota;

use crate::models::AgentToken;
use crate::schema::{AgentTokenCreate, AgentTokenListItem, AgentTokenSecret};
use crate::server::AgentEndpoint;
use crate::tokens::{AgentIdentity, AgentTokens};

#[derive(Clone)]
pub struct AgentCaller {
    pub scope: Scope,
    pub identity: AgentIdentity,
}

impl<S: Send + Sync> FromRequestParts<S> for AgentCaller {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let scope = Scope::from_request_parts(parts, state).await?;
        let authorization = parts.headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
        let secret = authorization.and_then(bearer_token).ok_or(RequestError::Unauthenticated)?;
        let identity = scope.get::<AgentTokens>().await?.identify(secret).await?;

        scope.get::<PersonQuota>().await?.spend(identity.user.id).await?;
        Ok(Self { scope, identity })
    }
}

pub fn tokens() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(list_tokens, create_token)).routes(routes!(revoke_token))
}

pub fn router() -> OpenApiRouter {
    tokens().routes(routes!(mcp))
}

#[utoipa::path(
    get,
    path = "/agent-tokens",
    tag = "agent_access",
    responses((status = OK, body = Vec<AgentTokenListItem>))
)]
async fn list_tokens(user: CurrentUser, tokens: Dep<AgentTokens>) -> Result<Json<Vec<AgentTokenListItem>>> {
    Ok(Json(tokens.list(&user).await?.into_iter().map(AgentToken::list_item).collect()))
}

#[utoipa::path(
    post,
    path = "/agent-tokens",
    tag = "agent_access",
    request_body = AgentTokenCreate,
    responses((status = CREATED, body = AgentTokenSecret))
)]
async fn create_token(
    user: CurrentUser,
    tokens: Dep<AgentTokens>,
    db: Db,
    Json(draft): Json<AgentTokenCreate>,
) -> Result<(StatusCode, Json<AgentTokenSecret>)> {
    let created = tokens.create(&user, draft).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    delete,
    path = "/agent-tokens/{token_id}",
    tag = "agent_access",
    params(("token_id" = Uuid, Path)),
    responses((status = NO_CONTENT))
)]
async fn revoke_token(
    user: CurrentUser,
    tokens: Dep<AgentTokens>,
    db: Db,
    Path(token_id): Path<Uuid>,
) -> Result<StatusCode> {
    tokens.revoke(&user, token_id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/mcp", tag = "agent_access", responses((status = OK), (status = UNAUTHORIZED)))]
async fn mcp(caller: AgentCaller, endpoint: Dep<AgentEndpoint>, request: Request) -> Result<Response> {
    caller.scope.db().commit().await?;
    Ok(endpoint.answer(caller, request).await)
}

fn bearer_token(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
