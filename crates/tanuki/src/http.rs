use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::rejection::{BytesRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, RawPathParams, Request};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::{Json as JsonBody, Router};
use bytes::{Bytes, BytesMut};
use garde::Validate;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::time::timeout;
use utoipa::ToSchema;

use crate::context::Context;
use crate::db::Db;
use crate::error::{Error, Failure, Result};
use crate::event::EventSink;
use crate::models::{Bot, User};
use crate::quota::PersonQuota;
use crate::schema::access::BotAccessLevel;
use crate::schema::{Problem, parse, validate};
use crate::scope::{Dep, Key, Scope, ScopeError};
use crate::services::{Access, Bots, Identities};

pub use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
pub use utoipa_axum::router::OpenApiRouter;
pub use utoipa_axum::routes;

const BODY_DEADLINE: Duration = Duration::from_secs(30);

pub struct CoreRoutes(pub Router);

pub struct LogoutPath(pub &'static str);

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct ErrorDetail {
    pub detail: String,
}

impl ErrorDetail {
    pub fn response(status: StatusCode, detail: impl Into<String>) -> Response {
        (status, JsonBody(Self { detail: detail.into() })).into_response()
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct InvalidDetail {
    pub detail: Vec<Problem>,
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum RequestError {
    #[error("this request carries no credentials Tanuki recognises")]
    #[failure(status = UNAUTHORIZED, name = "UnauthenticatedError")]
    Unauthenticated,
    #[error("the credentials weren't accepted: {reason}")]
    #[failure(status = UNAUTHORIZED, name = "InvalidCredentialsError")]
    InvalidCredentials { reason: String },
    #[error("only a Tanuki admin can do this")]
    #[failure(status = FORBIDDEN, name = "AdminRequiredError")]
    AdminRequired,
    #[error("the request body is larger than {limit} bytes")]
    #[failure(status = PAYLOAD_TOO_LARGE, name = "PayloadTooLargeError")]
    TooLarge { limit: usize },
    #[error("the request body is too large")]
    #[failure(status = PAYLOAD_TOO_LARGE, name = "PayloadTooLargeError")]
    BodyTooLarge,
    #[error("the request body stopped arriving")]
    #[failure(status = REQUEST_TIMEOUT, name = "BodyInterruptedError")]
    BodyInterrupted,
    #[error("{0}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "ValidationError")]
    Malformed(String),
}

impl From<PathRejection> for Error {
    fn from(rejection: PathRejection) -> Self {
        RequestError::Malformed(rejection.body_text()).into()
    }
}

impl From<QueryRejection> for Error {
    fn from(rejection: QueryRejection) -> Self {
        RequestError::Malformed(rejection.body_text()).into()
    }
}

impl From<BytesRejection> for Error {
    fn from(rejection: BytesRejection) -> Self {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return RequestError::BodyTooLarge.into();
        }

        RequestError::BodyInterrupted.into()
    }
}

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(Error))]
pub struct Path<T>(pub T);

pub struct Query<T>(pub T);

impl<S, T> FromRequestParts<S> for Query<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate<Context = ()>,
{
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let axum::extract::Query(value) = axum::extract::Query::<T>::from_request_parts(parts, state).await?;
        validate(&value)?;
        Ok(Self(value))
    }
}

pub struct Json<T>(pub T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        JsonBody(self.0).into_response()
    }
}

impl<S, T> FromRequest<S> for Json<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validate<Context = ()>,
{
    type Rejection = Error;

    async fn from_request(request: Request, state: &S) -> Result<Self> {
        if let Some(scope) = request.extensions().get::<Scope>() {
            scope.db().commit().await?;
        }

        let body = timeout(BODY_DEADLINE, Bytes::from_request(request, state)).await;
        let body = body.map_err(|_| RequestError::BodyInterrupted)??;
        let value = serde_json::from_slice(&body)
            .map_err(|error| RequestError::Malformed(format!("the body isn't valid JSON: {error}")))?;
        Ok(Self(parse(value)?))
    }
}

pub async fn read_body(body: Body, limit: usize) -> Result<Bytes> {
    read_body_within(body, limit, BODY_DEADLINE).await
}

pub async fn read_body_within(body: Body, limit: usize, deadline: Duration) -> Result<Bytes> {
    timeout(deadline, collect(body, limit)).await.map_err(|_| RequestError::BodyInterrupted)?
}

async fn collect(body: Body, limit: usize) -> Result<Bytes> {
    let announced = usize::try_from(body.size_hint().lower()).unwrap_or(usize::MAX);

    if announced > limit {
        return Err(RequestError::TooLarge { limit }.into());
    }

    let mut content = BytesMut::with_capacity(announced);
    let mut body = Limited::new(body, limit);

    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| match error.is::<LengthLimitError>() {
            true => RequestError::TooLarge { limit },
            false => RequestError::BodyInterrupted,
        })?;
        content.extend_from_slice(frame.data_ref().map_or(&[], |data| data));
    }

    Ok(content.freeze())
}

fn scope_of(parts: &Parts) -> Result<Scope> {
    parts.extensions.get::<Scope>().cloned().ok_or_else(|| ScopeError::Missing(Key::of::<Scope>()).into())
}

impl<S: Send + Sync> FromRequestParts<S> for Scope {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        scope_of(parts)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Db {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        Ok(scope_of(parts)?.db().clone())
    }
}

impl<S: Send + Sync> FromRequestParts<S> for EventSink {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        Ok(scope_of(parts)?.events().clone())
    }
}

impl<S: Send + Sync, T: ?Sized + Send + Sync + 'static> FromRequestParts<S> for Dep<T> {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        scope_of(parts)?.get().await
    }
}

macro_rules! person {
    ($name:ident) => {
        #[derive(Clone)]
        pub struct $name(pub Arc<User>);

        impl Deref for $name {
            type Target = User;

            fn deref(&self) -> &User {
                &self.0
            }
        }
    };
}

person!(CurrentUser);
person!(AdminUser);

pub struct OptionalUser(pub Option<Arc<User>>);

impl<S: Send + Sync> FromRequestParts<S> for OptionalUser {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        let scope = scope_of(parts)?;

        if let Some(known) = scope.peek::<User>() {
            return Ok(Self(Some(known.into_inner())));
        }

        let context = scope.get::<Context>().await?;

        for source in context.registry.identity_sources() {
            if let Some(verified) = source.identify(&scope, parts).await? {
                let user = scope.get::<dyn Identities>().await?.resolve(&verified).await?;
                scope.get::<PersonQuota>().await?.spend(user.id).await?;
                let user = Arc::new(user);
                let _ = scope.supply(user.clone());
                return Ok(Self(Some(user)));
            }
        }

        Ok(Self(None))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let OptionalUser(user) = OptionalUser::from_request_parts(parts, state).await?;
        Ok(Self(user.ok_or(RequestError::Unauthenticated)?))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for AdminUser {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        let identities = scope_of(parts)?.get::<dyn Identities>().await?;

        if !identities.is_admin(&user) {
            return Err(RequestError::AdminRequired.into());
        }

        Ok(Self(user))
    }
}

async fn bot_in_path<S: Send + Sync>(parts: &mut Parts, state: &S, level: BotAccessLevel) -> Result<Bot> {
    let params = RawPathParams::from_request_parts(parts, state)
        .await
        .map_err(|rejection| RequestError::Malformed(rejection.body_text()))?;
    let name = params.iter().find(|(key, _)| *key == "name").map(|(_, name)| name.to_owned());
    let name = name.ok_or_else(|| RequestError::Malformed("the path names no bot".to_owned()))?;
    let user = CurrentUser::from_request_parts(parts, state).await?;
    let scope = scope_of(parts)?;
    let bot = scope.get::<dyn Bots>().await?.get(&name).await?;

    scope.get::<dyn Access>().await?.require(&bot, Some(user.id), level).await?;
    Ok(bot)
}

macro_rules! bot {
    ($name:ident, $level:ident) => {
        pub struct $name(pub Bot);

        impl Deref for $name {
            type Target = Bot;

            fn deref(&self) -> &Bot {
                &self.0
            }
        }

        impl<S: Send + Sync> FromRequestParts<S> for $name {
            type Rejection = Error;

            async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
                bot_in_path(parts, state, BotAccessLevel::$level).await.map(Self)
            }
        }
    };
}

bot!(UsableBot, Use);
bot!(EditableBot, Edit);
bot!(OwnedBot, Owner);
