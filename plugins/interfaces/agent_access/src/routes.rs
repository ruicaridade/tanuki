use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::response::Response;
use tanuki::http::{CurrentUser, Json, Path, RequestError, Router, StatusCode, delete, get, header, post};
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

pub fn tokens() -> Router {
    Router::new()
        .route("/agent-tokens", get(list_tokens).post(create_token))
        .route("/agent-tokens/{token_id}", delete(revoke_token))
}

pub fn router() -> Router {
    tokens().route("/mcp", post(mcp))
}

async fn list_tokens(user: CurrentUser, tokens: Dep<AgentTokens>) -> Result<Json<Vec<AgentTokenListItem>>> {
    Ok(Json(tokens.list(&user).await?.into_iter().map(AgentToken::list_item).collect()))
}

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

async fn mcp(caller: AgentCaller, endpoint: Dep<AgentEndpoint>, request: Request) -> Result<Response> {
    caller.scope.db().commit().await?;
    Ok(endpoint.answer(caller, request).await)
}

fn bearer_token(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
