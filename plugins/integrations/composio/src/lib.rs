mod answers;
mod apps;
mod catalog;
mod client;
mod connection;
mod errors;
mod routes;
mod rules;
mod schema;
mod text;
mod tools;

use serde_json::{Value, json};
use tanuki_plugin::protocol::{
    ConnectionCheck, PluginContext, ResolvedTool, TurnOffer, WebAnswer, WebRequest,
};
use tanuki_plugin::{Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, parse, render};
use url::Url;

use crate::client::ComposioServer;
use crate::connection::ComposioCredential;
use crate::rules::Rules;
use crate::tools::ComposioTools;

const NAME: &str = "composio";
const ENDPOINT: &str = "https://connect.composio.dev/mcp";
const INSTRUCTIONS: &str = include_str!("../prompts/composio.md.j2");

pub struct Composio {
    server: ComposioServer,
}

impl Composio {
    pub fn at(endpoint: Url) -> Result<Self> {
        Ok(Self { server: ComposioServer::new(endpoint)? })
    }

    fn tools_of(&self, context: &PluginContext) -> Result<ComposioTools> {
        let held = context.connection.as_ref();
        let held = held.ok_or_else(|| Refusal::refused("this bot has no Composio connection"))?;
        let api = self.server.open(ComposioCredential::read(held)?);
        Ok(ComposioTools::new(api, Rules::of(context)?))
    }
}

impl Default for Composio {
    fn default() -> Self {
        let endpoint = Url::parse(ENDPOINT).expect("a valid address");
        Self::at(endpoint).expect("an address that uses HTTPS")
    }
}

#[async_trait]
impl Plugin for Composio {
    fn tools(&self) -> Vec<Tool> {
        tools::list()
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let apps = Rules::of(&context)?.usable_apps().await?;
        let instructions = render(INSTRUCTIONS, json!({ "apps": apps }))?;
        Ok(TurnOffer { instructions: Some(instructions), ..TurnOffer::default() })
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        self.tools_of(&call.context)?.call(&call).await
    }

    async fn resolve(&self, call: ToolCall) -> Result<Option<ResolvedTool>> {
        self.tools_of(&call.context)?.resolve(&call).await
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential: ComposioCredential = parse(Value::Object(connection.credential))?;
        Ok(self.server.open(credential).check().await?)
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        routes::answer(&self.server, request).await
    }
}
