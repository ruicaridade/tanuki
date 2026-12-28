mod client;
mod connection;
mod details;
mod errors;
mod events;
mod issues;
mod schema;
mod subscription;
mod text;
mod tools;
mod webhook;
mod wire;

use std::env;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tanuki_plugin::protocol::{
    ConnectionCheck, PluginContext, ResolvedTool, SubscriptionCheck, TurnOffer, WebAnswer, WebRequest,
};
use tanuki_plugin::{Core, Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, parse, render};

use crate::client::SentryApi;
use crate::connection::{Assignment, SentryConnectionSettings, SentryCredential};
use crate::tools::READS;

pub use crate::connection::SentryWebhook;

const WEBHOOK: &str = "TANUKI_SENTRY_WEBHOOK";
const DELIVERY_BYTES: usize = 1_048_576;
const INSTRUCTIONS: &str = include_str!("../prompts/sentry.md.j2");

pub struct Sentry {
    api: SentryApi,
    webhook: Option<SentryWebhook>,
}

impl Sentry {
    pub fn new(webhook: Option<SentryWebhook>) -> Self {
        Self { api: SentryApi::default(), webhook }
    }

    pub fn from_environment() -> Result<Self> {
        let Some(webhook) = env::var(WEBHOOK).ok().filter(|webhook| !webhook.trim().is_empty()) else {
            return Ok(Self::new(None));
        };

        let unusable = |reason: String| Refusal::permanent(format!("{WEBHOOK} can't be used: {reason}"));
        let webhook: Value = serde_json::from_str(&webhook).map_err(|error| unusable(error.to_string()))?;
        let webhook = parse(webhook).map_err(|error| unusable(error.to_string()))?;
        Ok(Self::new(Some(webhook)))
    }
}

#[async_trait]
impl Plugin for Sentry {
    fn tools(&self) -> Vec<Tool> {
        tools::list()
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let Assignment { settings, bot_settings, .. } = Assignment::read(&context)?;
        let values = json!({
            "organization": settings.organization,
            "projects": bot_settings.projects,
            "read_only": settings.read_only,
            "webhook": self.webhook.as_ref().is_some_and(|webhook| webhook.serves(&settings)),
        });

        Ok(TurnOffer {
            instructions: Some(render(INSTRUCTIONS, values)?),
            tools: settings.read_only.then(|| READS.map(str::to_owned).into()),
            ..TurnOffer::default()
        })
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        tools::call(&self.api, &call).await
    }

    async fn resolve(&self, call: ToolCall) -> Result<Option<ResolvedTool>> {
        tools::resolve(&self.api, call).await
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential: SentryCredential = parse(Value::Object(connection.credential))?;
        let settings: SentryConnectionSettings = parse(Value::Object(connection.settings))?;

        self.api.connect(&credential, &settings).list_projects().await?;
        Ok(())
    }

    async fn receive(&self, request: WebRequest) -> Result<WebAnswer> {
        let Some(webhook) = &self.webhook else {
            return Ok(answer(404, None));
        };

        let body = STANDARD.decode(&request.body_base64).map_err(Refusal::refused)?;

        if body.len() > DELIVERY_BYTES {
            let reason = format!("the request body is larger than {DELIVERY_BYTES} bytes");
            return Ok(answer(413, Some(&reason)));
        }

        let signature = header(&request.headers, "sentry-hook-signature");
        let resource = header(&request.headers, "sentry-hook-resource");
        let regression = match webhook.read(&body, signature, resource) {
            Ok(Some(regression)) => regression,
            Ok(None) => return Ok(answer(200, None)),
            Err(invalid) => return Ok(answer(400, Some(&invalid.to_string()))),
        };

        let assignments = Core::from(request.core).list_assignments().await?;
        let events = webhook.announce(&regression, assignments)?;
        Ok(WebAnswer { events, ..answer(200, None) })
    }

    async fn refuses(&self, check: SubscriptionCheck) -> Result<Option<String>> {
        subscription::refuses(self.webhook.as_ref(), check).await
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    let found = headers.iter().find(|(header, _)| header.eq_ignore_ascii_case(name));
    found.map(|(_, value)| value.as_str()).unwrap_or_default()
}

fn answer(status: u16, detail: Option<&str>) -> WebAnswer {
    let body = detail.map(|detail| json!({ "detail": detail }).to_string());
    let headers = body.iter().map(|_| ("content-type".to_owned(), "application/json".to_owned()));

    WebAnswer {
        status,
        headers: headers.collect(),
        body_base64: STANDARD.encode(body.unwrap_or_default()),
        events: Vec::new(),
    }
}
