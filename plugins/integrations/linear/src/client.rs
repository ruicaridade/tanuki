use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tanuki_plugin::WriteOutcome;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::NAME;
use crate::errors::{LinearError, capped, describe};
use crate::schema::{Assignment, LinearCredential, LinearSettings};

const TIMEOUT: Duration = Duration::from_secs(30);
const REFRESH_MARGIN: TimeDelta = TimeDelta::hours(1);
const RATE_LIMITED: &str = "RATELIMITED";

pub type Answer<T> = std::result::Result<T, LinearError>;

#[derive(Clone)]
pub struct Endpoints {
    pub grant: String,
    pub graphql: String,
    pub mcp: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            grant: "https://api.linear.app/oauth/token".to_owned(),
            graphql: "https://api.linear.app/graphql".to_owned(),
            mcp: "https://mcp.linear.app/mcp/readonly".to_owned(),
        }
    }
}

#[derive(Clone, Copy)]
enum LinearScopes {
    Read,
    Write,
}

impl LinearScopes {
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "read,write",
        }
    }
}

pub struct LinearApp {
    connection_id: Uuid,
    connection: String,
    client_id: String,
    client_secret: SecretString,
    scopes: LinearScopes,
}

impl LinearApp {
    pub fn of(assignment: &Assignment) -> Self {
        Self {
            connection_id: assignment.connection_id,
            connection: assignment.connection.clone(),
            client_id: assignment.settings.client_id.clone(),
            client_secret: assignment.client_secret.clone(),
            scopes: if assignment.writable() { LinearScopes::Write } else { LinearScopes::Read },
        }
    }

    pub fn to_check(credential: LinearCredential, settings: LinearSettings) -> Self {
        Self {
            connection_id: Uuid::nil(),
            connection: NAME.to_owned(),
            client_id: settings.client_id,
            client_secret: credential.client_secret,
            scopes: if settings.read_only { LinearScopes::Read } else { LinearScopes::Write },
        }
    }

    fn fingerprint(&self) -> [u8; 32] {
        let secret = self.client_secret.expose_secret();
        Sha256::digest([&self.client_id, secret, self.scopes.as_str()].join("\n")).into()
    }

    fn refused(&self, reason: impl AsRef<str>) -> LinearError {
        LinearError::Unauthorized { connection: self.connection.clone(), reason: capped(reason.as_ref()) }
    }
}

struct HeldToken {
    fingerprint: [u8; 32],
    value: SecretString,
    expires_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Grant {
    access_token: SecretString,
    expires_in: u32,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct GraphqlAnswer {
    #[serde(default)]
    data: Value,
    #[serde(default)]
    errors: Vec<GraphqlError>,
}

#[derive(Deserialize)]
struct GraphqlError {
    message: String,
    extensions: Option<GraphqlErrorDetails>,
}

#[derive(Deserialize)]
struct GraphqlErrorDetails {
    code: Option<String>,
}

pub struct LinearClient {
    pub endpoints: Endpoints,
    http: Client,
    tokens: Mutex<HashMap<Uuid, Arc<Mutex<Option<HeldToken>>>>>,
}

impl Default for LinearClient {
    fn default() -> Self {
        Self::new(Endpoints::default())
    }
}

impl LinearClient {
    pub fn new(endpoints: Endpoints) -> Self {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build();
        let http = http.expect("the platform's certificates can be read");
        Self { http, endpoints, tokens: Mutex::default() }
    }

    pub async fn token(&self, app: &LinearApp) -> Answer<String> {
        let slot = self.tokens.lock().await.entry(app.connection_id).or_default().clone();
        let mut held = slot.lock().await;
        let fingerprint = app.fingerprint();
        let usable = |token: &&HeldToken| {
            token.fingerprint == fingerprint && token.expires_at - REFRESH_MARGIN > Utc::now()
        };

        if let Some(token) = held.as_ref().filter(usable) {
            return Ok(token.value.expose_secret().to_owned());
        }

        let grant = self.mint(app).await?;
        let expires_at = Utc::now() + TimeDelta::seconds(grant.expires_in.into());
        *held = Some(HeldToken { fingerprint, value: grant.access_token.clone(), expires_at });
        Ok(grant.access_token.expose_secret().to_owned())
    }

    pub async fn forget(&self, app: &LinearApp, rejected: &SecretString) {
        let Some(slot) = self.tokens.lock().await.get(&app.connection_id).cloned() else {
            return;
        };

        slot.lock().await.take_if(|token| token.value.expose_secret() == rejected.expose_secret());
    }

    async fn mint(&self, app: &LinearApp) -> Answer<Grant> {
        let sent = self
            .http
            .post(&self.endpoints.grant)
            .basic_auth(&app.client_id, Some(app.client_secret.expose_secret()))
            .form(&[("grant_type", "client_credentials"), ("scope", app.scopes.as_str())])
            .send()
            .await;
        let response = sent.map_err(|error| app.refused(describe(&error)))?;
        let status = response.status();
        let body = response.bytes().await.map_err(|error| app.refused(describe(&error)))?;

        if status != StatusCode::OK {
            let refusal = serde_json::from_slice::<Refusal>(&body).ok();
            let reason = refusal.map(|refusal| refusal.error_description.unwrap_or(refusal.error));
            return Err(app.refused(reason.unwrap_or_else(|| format!("HTTP {}", status.as_u16()))));
        }

        serde_json::from_slice(&body).map_err(|_| app.refused("the token response was malformed"))
    }
}

pub struct LinearAccess<'a> {
    client: &'a LinearClient,
    app: LinearApp,
}

impl<'a> LinearAccess<'a> {
    pub fn new(client: &'a LinearClient, app: LinearApp) -> Self {
        Self { client, app }
    }

    pub async fn execute<T: DeserializeOwned>(&self, document: &str, variables: Value) -> Answer<T> {
        let response = self.post(&json!({ "query": document, "variables": variables })).await?;
        let status = response.status();
        let body = response.bytes().await.map_err(|error| LinearError::unanswered(&error))?;
        let outcome = WriteOutcome::answered(status);
        let answer: GraphqlAnswer = serde_json::from_slice(&body)
            .map_err(|_| LinearError::write(outcome, format!("HTTP {}", status.as_u16())))?;

        if !answer.errors.is_empty() {
            let mut codes =
                answer.errors.iter().filter_map(|error| error.extensions.as_ref()?.code.as_deref());
            let limited = codes.any(|code| code == RATE_LIMITED);
            let reasons: Vec<_> = answer.errors.into_iter().map(|error| error.message).collect();
            let outcome = if limited { WriteOutcome::Unavailable } else { outcome };
            return Err(LinearError::write(outcome, reasons.join("; ")));
        }

        if answer.data.is_null() {
            return Err(LinearError::api(format!("HTTP {} with no data", status.as_u16())));
        }

        serde_json::from_value(answer.data)
            .map_err(|_| LinearError::api("Linear's answer has an unexpected shape"))
    }

    async fn post(&self, request: &Value) -> Answer<Response> {
        let token = self.client.token(&self.app).await?;
        let response = self.send(request, &token).await?;

        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok(response);
        }

        self.client.forget(&self.app, &token.into()).await;
        self.send(request, &self.client.token(&self.app).await?).await
    }

    async fn send(&self, request: &Value, token: &str) -> Answer<Response> {
        let LinearClient { http, endpoints, .. } = self.client;
        let sent = http.post(&endpoints.graphql).bearer_auth(token).json(request).send().await;
        sent.map_err(|error| LinearError::unanswered(&error))
    }
}
