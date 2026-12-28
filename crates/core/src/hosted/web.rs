use std::collections::BTreeMap;

use axum::body::Body;
use axum::extract::{FromRequestParts, RawPathParams, Request};
use axum::http::header::{
    ACCEPT, ACCEPT_LANGUAGE, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, IF_NONE_MATCH, SET_COOKIE,
    TRANSFER_ENCODING, USER_AGENT,
};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method};
use axum::response::Response;
use axum::routing::{MethodFilter, on};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tanuki::http::{
    AdminUser, CurrentUser, EditableBot, OptionalUser, OwnedBot, RequestError, Router, StatusCode, UsableBot,
    read_body,
};
use tanuki::prelude::*;
use tanuki::protocol::{PluginBot, PluginEvent, PluginUser, WebAnswer, WebRequest};
use tanuki::scope::Key;
use tanuki::scope::ScopeError;
use tanuki::services::Identities;

use crate::hosted::access::Grant;
use crate::hosted::events::About;
use crate::hosted::host::{PluginRefusal, QUESTION_LIMIT};
use crate::hosted::manifest::{RouteAccess, RouteManifest};
use crate::hosted::plugin::HostedPlugin;

pub const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

const BODY_LIMIT: usize = 1024 * 1024;
const AVATARS: &str = "avatars";
const FORWARDED: [HeaderName; 5] = [ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, IF_NONE_MATCH, USER_AGENT];
const KEPT: [HeaderName; 4] = [CONNECTION, CONTENT_LENGTH, SET_COOKIE, TRANSFER_ENCODING];

#[derive(Debug, thiserror::Error, Failure)]
pub enum WebError {
    #[error("{0}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "PluginRequestRefusedError")]
    Refused(String),
    #[error("{0}")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "PluginRequestFailedError")]
    Failed(String),
}

impl DashboardRoutes for HostedPlugin {
    fn dashboard_routes(&self) -> Router {
        Router::new().nest(&format!("/{}", self.label()), self.web_routes(true))
    }
}

impl DashboardFrontend for HostedPlugin {
    fn dashboard_assets(&self) -> DashboardAssets {
        self.definition.pages.unwrap_or_default()
    }
}

impl HostedPlugin {
    pub fn web_routes(&self, only_dashboard: bool) -> Router {
        let routes = self.definition.manifest.routes.iter();
        let served = routes.filter(|route| route.dashboard || !only_dashboard);

        served.fold(Router::new(), |router, route| {
            let method: Method = route.method.parse().expect("the manifest names known methods");
            let method = MethodFilter::try_from(method).expect("the manifest names known methods");
            let plugin = self.clone();
            let handler = move |request: Request| {
                let plugin = plugin.clone();
                async move { plugin.answer(route, request).await }
            };
            router.route(&route.path, on(method, handler))
        })
    }

    async fn answer(&self, route: &'static RouteManifest, request: Request) -> Result<Response> {
        let (mut parts, body) = request.into_parts();
        let scope = scope_of(&parts)?;
        let bot = check_access(&route.access, &mut parts).await?;
        let user = if route.access.contains(&RouteAccess::Public) {
            None
        } else {
            let OptionalUser(user) = OptionalUser::from_request_parts(&mut parts, &()).await?;
            user
        };
        let parameters = RawPathParams::from_request_parts(&mut parts, &())
            .await
            .map_err(|rejection| RequestError::Malformed(rejection.body_text()))?;
        let parameters = parameters.iter().map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
        let user = match user {
            Some(user) => Some(describe_user(&scope, &user).await?),
            None => None,
        };
        let bot = bot.map(|bot| self.describe_bot(&bot));
        scope.db().commit().await?;

        let asked = Asked { route: Some(route.path.clone()), parameters, user, bot };
        let headers = parts.headers.iter().filter(|(name, _)| FORWARDED.contains(name));
        let headers = list_headers(headers);
        let request = self.describe_request(&parts, headers, body, asked).await?;
        let answer = self.program.ask("request", &request, QUESTION_LIMIT).await;
        let (response, events) = self.respond(answer.map_err(refused)?)?;

        self.record(scope.events(), events, About::default()).await?;
        scope.db().commit().await?;
        Ok(response)
    }

    pub async fn receive_webhook(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let (parts, body) = request.into_parts();
        let headers = parts.headers.iter().filter(|(name, _)| *name != COOKIE);
        let headers = list_headers(headers);

        scope.db().commit().await?;
        let request = self.describe_request(&parts, headers, body, Asked::default()).await?;
        let answer = self.program.ask("receive", &request, QUESTION_LIMIT).await;
        let (response, events) = self.respond(answer.map_err(failed)?)?;
        Ok(Ingress { response, events: self.take_in(scope, events).await? })
    }

    pub async fn take_in(&self, scope: &Scope, events: Vec<PluginEvent>) -> Result<Vec<Occurrence>> {
        let mut received = Vec::with_capacity(events.len());

        for (event, delay) in self.read_events(events, About::default())? {
            let event = self.link_to_post(scope, event).await?;

            match delay {
                Some(delay) => drop(scope.events().emit_after(delay, event).await?),
                None => received.push(event),
            }
        }

        Ok(received)
    }

    async fn describe_request(
        &self,
        parts: &Parts,
        headers: Vec<(String, String)>,
        body: Body,
        asked: Asked,
    ) -> Result<WebRequest> {
        let body = read_body(body, BODY_LIMIT).await?;
        let grant = Grant { from_request: asked.route.is_some(), ..Grant::default() };

        Ok(WebRequest {
            method: parts.method.to_string(),
            path: parts.uri.path().to_owned(),
            route: asked.route,
            parameters: asked.parameters,
            query: parts.uri.query().unwrap_or_default().to_owned(),
            headers,
            body_base64: BASE64_STANDARD.encode(body),
            user: asked.user,
            bot: asked.bot,
            core: self.program.core(QUESTION_LIMIT, grant)?,
        })
    }

    fn respond(&self, answer: Option<WebAnswer>) -> Result<(Response, Vec<PluginEvent>)> {
        let answer = answer.ok_or_else(|| PluginError::NotFound { name: self.label().to_owned() })?;
        let body = BASE64_STANDARD.decode(&answer.body_base64).map_err(|_| self.unreadable())?;
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = StatusCode::from_u16(answer.status).map_err(|_| self.unreadable())?;
        *response.headers_mut() = read_headers(&answer.headers).ok_or_else(|| self.unreadable())?;
        Ok((response, answer.events))
    }

    async fn link_to_post(&self, scope: &Scope, mut event: Occurrence) -> Result<Occurrence> {
        let Some(chat) = self.definition.chat().filter(|chat| chat.origin == event.name()) else {
            return Ok(event);
        };
        let author = event.on::<dyn Conversational>().and_then(|event| event.author_bot_id());

        if author.is_none() {
            return Ok(event);
        }

        let key = event.envelope.key.as_deref().and_then(|key| key.strip_prefix(event.name()));
        let key = key.zip(chat.receipt.as_deref()).map(|(place, receipt)| format!("{receipt}{place}"));
        let posted = match key {
            Some(key) => scope.events().log().find(scope.db(), &key).await?,
            None => None,
        };

        let Some(posted) = posted.filter(|posted| self.owns(posted)) else {
            let limit = scope.get::<Context>().await?.settings.hop_limit;
            event.envelope.hops = limit.saturating_sub(1);
            return Ok(event);
        };

        let trace_parent = posted.envelope.trace_parent.clone();
        let hops = posted.envelope.hops;
        event.envelope.causation_id = Some(posted.envelope.id);
        event.envelope.correlation_id = Some(posted.envelope.chain_id());
        event.envelope.hops = hops;
        event.envelope.trace_parent = trace_parent;
        Ok(event)
    }
}

#[derive(Default)]
struct Asked {
    route: Option<String>,
    parameters: BTreeMap<String, String>,
    user: Option<PluginUser>,
    bot: Option<PluginBot>,
}

pub fn is_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    let plain = |text: &str| {
        !text.is_empty()
            && text.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_.~".contains(letter))
    };
    let parameter =
        |part: &str| part.strip_prefix('{').and_then(|part| part.strip_suffix('}')).is_some_and(plain);
    let mut parts = rest.split('/');

    rest.is_empty() || (!rest.starts_with(AVATARS) && parts.all(|part| plain(part) || parameter(part)))
}

pub fn shape(path: &str) -> String {
    let parts = path.split('/').map(|part| if part.starts_with('{') { "{}" } else { part });
    parts.collect::<Vec<_>>().join("/")
}

pub async fn describe_user(scope: &Scope, user: &User) -> Result<PluginUser> {
    let detail = scope.get::<dyn Identities>().await?.detail(user);
    Ok(PluginUser { id: detail.id, email: detail.email, admin: detail.admin })
}

async fn check_access(access: &[RouteAccess], parts: &mut Parts) -> Result<Option<Bot>> {
    let mut bot = None;

    for access in access {
        match access {
            RouteAccess::User => drop(CurrentUser::from_request_parts(parts, &()).await?),
            RouteAccess::Admin => drop(AdminUser::from_request_parts(parts, &()).await?),
            RouteAccess::UsableBot => bot = Some(UsableBot::from_request_parts(parts, &()).await?.0),
            RouteAccess::EditableBot => bot = Some(EditableBot::from_request_parts(parts, &()).await?.0),
            RouteAccess::OwnedBot => bot = Some(OwnedBot::from_request_parts(parts, &()).await?.0),
            RouteAccess::Public => {}
        }
    }

    Ok(bot)
}

fn scope_of(parts: &Parts) -> Result<Scope> {
    parts.extensions.get::<Scope>().cloned().ok_or_else(|| ScopeError::Missing(Key::of::<Scope>()).into())
}

fn list_headers<'a>(
    headers: impl Iterator<Item = (&'a HeaderName, &'a HeaderValue)>,
) -> Vec<(String, String)> {
    let readable = headers.filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?)));
    readable.map(|(name, value)| (name.to_owned(), value.to_owned())).collect()
}

fn read_headers(headers: &[(String, String)]) -> Option<HeaderMap> {
    let mut read = HeaderMap::new();

    for (name, value) in headers {
        let name: HeaderName = name.parse().ok()?;

        if !KEPT.contains(&name) {
            read.append(name, value.parse().ok()?);
        }
    }

    Some(read)
}

fn refused(error: Error) -> Error {
    match error.find::<PluginRefusal>() {
        Some(refusal) => WebError::Refused(refusal.to_string()).into(),
        None => error,
    }
}

fn failed(error: Error) -> Error {
    match error.find::<PluginRefusal>() {
        Some(refusal) if !refusal.permanent() => WebError::Failed(refusal.to_string()).into(),
        _ => refused(error),
    }
}
