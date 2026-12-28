use std::sync::LazyLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tanuki_protocol::{
    ConnectionAssignment, CoreAccess, PluginBot, PluginConnection, PluginContext, PluginEvent, PluginFailure,
    PluginOccurrence, PluginPermission, PluginUser, ToolDecision,
};
use uuid::Uuid;

use crate::refusal::{Refusal, Result};

const CALL_LIMIT: Duration = Duration::from_secs(300);

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder().timeout(CALL_LIMIT).redirect(Policy::none()).no_proxy().build();
    client.expect("the platform's certificates can be read")
});

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BotProfile {
    #[serde(flatten)]
    pub bot: PluginBot,
    pub description: String,
    pub avatar: Value,
}

#[derive(Clone, Serialize)]
pub struct NewConnection {
    pub name: String,
    pub credential: Map<String, Value>,
    pub settings: Map<String, Value>,
    pub bot_id: Uuid,
    pub bot_settings: Map<String, Value>,
    pub user_id: Uuid,
}

#[derive(Clone)]
pub struct Core(CoreAccess);

impl From<CoreAccess> for Core {
    fn from(access: CoreAccess) -> Self {
        Self(access)
    }
}

impl Core {
    pub fn of(context: &PluginContext) -> Result<Self> {
        let access = context.core.clone();
        access.map(Self).ok_or_else(|| Refusal::unwritten("this call can't ask Tanuki anything"))
    }

    pub fn public_url(&self) -> &str {
        &self.0.public_url
    }

    pub fn turn_timeout(&self) -> Duration {
        Duration::from_secs(self.0.turn_timeout_seconds)
    }

    pub async fn find_bot(&self, bot_id: Uuid) -> Result<Option<PluginBot>> {
        self.ask("bots/find", &json!({ "bot_id": bot_id })).await
    }

    pub async fn describe_bot(&self, bot_id: Uuid) -> Result<Option<BotProfile>> {
        self.ask("bots/describe", &json!({ "bot_id": bot_id })).await
    }

    pub async fn list_bots(&self, usable_by: Option<Uuid>) -> Result<Vec<PluginBot>> {
        self.ask("bots/list", &json!({ "usable_by": usable_by })).await
    }

    pub async fn may_use(&self, bot_id: Uuid, user_id: Uuid) -> Result<bool> {
        self.ask("bots/may-use", &json!({ "bot_id": bot_id, "user_id": user_id })).await
    }

    pub async fn may_edit(&self, bot_id: Uuid, user_id: Uuid) -> Result<bool> {
        self.ask("bots/may-edit", &json!({ "bot_id": bot_id, "user_id": user_id })).await
    }

    pub async fn draw_avatar(&self, avatar: &Value, size: u32) -> Result<Vec<u8>> {
        let image: String = self.ask("avatars/draw", &json!({ "avatar": avatar, "size": size })).await?;
        STANDARD.decode(image).map_err(|_| Refusal::new("Tanuki sent a picture that can't be read"))
    }

    pub async fn find_user(&self, email: &str) -> Result<Option<PluginUser>> {
        self.ask("users/find", &json!({ "email": email })).await
    }

    pub async fn get_user(&self, user_id: Uuid) -> Result<Option<PluginUser>> {
        self.ask("users/find", &json!({ "user_id": user_id })).await
    }

    pub async fn find_linked_user(&self, external_id: &str) -> Result<Option<PluginUser>> {
        self.ask("users/linked", &json!({ "external_id": external_id })).await
    }

    pub async fn bot_connection(&self, bot_id: Uuid) -> Result<Option<PluginConnection>> {
        self.ask("connections/of-bot", &json!({ "bot_id": bot_id })).await
    }

    pub async fn list_connections(&self) -> Result<Vec<PluginConnection>> {
        self.ask("connections/list", &json!({})).await
    }

    pub async fn list_assignments(&self) -> Result<Vec<ConnectionAssignment>> {
        self.ask("connections/assignments", &json!({})).await
    }

    pub async fn list_tool_grants(&self, bot_id: Uuid) -> Result<Vec<String>> {
        self.ask("permissions/granted", &json!({ "bot_id": bot_id })).await
    }

    pub async fn decide_tools(
        &self,
        bot_id: Uuid,
        permissions: &[PluginPermission],
    ) -> Result<Vec<ToolDecision>> {
        let question = json!({ "bot_id": bot_id, "permissions": permissions });
        let decisions: Vec<ToolDecision> = self.ask("permissions/decide", &question).await?;

        if decisions.len() != permissions.len() {
            return Err(Refusal::unwritten("Tanuki didn't decide about every tool"));
        }

        Ok(decisions)
    }

    pub async fn create_connection(&self, connection: &NewConnection) -> Result<Option<Uuid>> {
        self.ask("connections/create", connection).await
    }

    pub async fn get_event(&self, event_id: Uuid) -> Result<Option<PluginOccurrence>> {
        self.ask("events/get", &json!({ "event_id": event_id })).await
    }

    pub async fn caused(&self, causation_id: Uuid, types: &[&str]) -> Result<Vec<PluginOccurrence>> {
        self.ask("events/caused", &json!({ "causation_id": causation_id, "types": types })).await
    }

    pub async fn emit(&self, events: Vec<PluginEvent>) -> Result {
        self.ask("events/emit", &json!({ "events": events })).await
    }

    pub async fn ensure_subscription(&self, bot_id: Uuid, subscription: &Value) -> Result {
        self.ask("subscriptions/ensure", &json!({ "bot_id": bot_id, "subscription": subscription })).await
    }

    pub async fn list_subscriptions(&self, event_types: &[&str]) -> Result<Vec<Value>> {
        self.ask("subscriptions/list", &json!({ "event_types": event_types })).await
    }

    pub async fn find_last_turn(
        &self,
        bot_id: Uuid,
        conversation_key: &str,
    ) -> Result<Option<PluginOccurrence>> {
        self.ask("turns/last", &json!({ "bot_id": bot_id, "conversation_key": conversation_key })).await
    }

    pub async fn tell_requester(&self, event_id: Uuid, text: &str, topic: &str) -> Result {
        self.ask("notices/tell-requester", &json!({ "event_id": event_id, "text": text, "topic": topic }))
            .await
    }

    pub async fn seal(&self, value: &str) -> Result<String> {
        self.ask("secrets/seal", &json!({ "value": value })).await
    }

    pub async fn open(&self, sealed: &str) -> Result<String> {
        self.ask("secrets/open", &json!({ "sealed": sealed })).await
    }

    pub async fn find_event(&self, key: &str) -> Result<Option<PluginOccurrence>> {
        self.ask("events/find", &json!({ "key": key })).await
    }

    pub async fn read_message_file(&self, file: &Value) -> Result<Vec<u8>> {
        let request = self.post("files/read").json(&json!({ "file": file }));
        answered(request).await
    }

    pub async fn read_workspace_file(&self, path: &str, limit: usize) -> Result<Vec<u8>> {
        let request = self.post("workspace/read").json(&json!({ "path": path, "limit": limit }));
        answered(request).await
    }

    pub async fn write_workspace_file(&self, path: &str, content: Vec<u8>) -> Result {
        let request = self.post("workspace/write").query(&[("path", path)]);
        answered(request.header(CONTENT_TYPE, "application/octet-stream").body(content)).await.map(drop)
    }

    pub async fn ask<T: DeserializeOwned>(&self, question: &str, body: &impl Serialize) -> Result<T> {
        let answer = answered(self.post(question).json(body)).await?;
        serde_json::from_slice(&answer).map_err(|_| Refusal::new("Tanuki sent something unexpected"))
    }

    fn post(&self, question: &str) -> RequestBuilder {
        let url = format!("{}/plugin-api/{question}", self.0.url.trim_end_matches('/'));
        CLIENT.post(url).bearer_auth(&self.0.token)
    }
}

async fn answered(request: RequestBuilder) -> Result<Vec<u8>> {
    let response = request.send().await.map_err(|_| Refusal::new("Tanuki couldn't be reached"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|_| Refusal::new("Tanuki's answer was lost"))?;

    if status == StatusCode::OK {
        return Ok(body.into());
    }

    let failure: Option<PluginFailure> = serde_json::from_slice(&body).ok();
    Err(failure.map_or_else(|| Refusal::new(format!("Tanuki answered HTTP {status}")), Refusal))
}
