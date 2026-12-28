mod answers;
mod client;
mod connection;
mod errors;
mod moment;
mod schema;
mod summary;
mod tools;
mod trace;

use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use tanuki_plugin::protocol::{ConnectionCheck, PluginContext, TurnOffer};
use tanuki_plugin::{Plugin, Result, Tool, ToolAnswer, ToolCall, async_trait, parse, render};

use crate::client::DatadogApi;
use crate::connection::{Assignment, DatadogSettings};
use crate::tools::DatadogTools;

const TIMEOUT: Duration = Duration::from_secs(30);
const INSTRUCTIONS: &str = include_str!("../prompts/datadog.md.j2");

pub struct Datadog {
    http: Client,
}

impl Default for Datadog {
    fn default() -> Self {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build();
        Self { http: http.expect("the platform's certificates can be read") }
    }
}

#[async_trait]
impl Plugin for Datadog {
    fn tools(&self) -> Vec<Tool> {
        tools::list()
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let Assignment { settings, defaults, .. } = Assignment::read(&context)?;
        let values = json!({
            "site": settings.site.to_string(),
            "service": defaults.service,
            "env": defaults.env,
        });

        Ok(TurnOffer { instructions: Some(render(INSTRUCTIONS, values)?), ..TurnOffer::default() })
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        let Assignment { credential, settings, defaults } = Assignment::read(&call.context)?;
        let api = DatadogApi::new(self.http.clone(), credential, settings.site);

        DatadogTools::new(api, defaults).call(&call).await
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential = parse(Value::Object(connection.credential))?;
        let settings: DatadogSettings = parse(Value::Object(connection.settings))?;

        DatadogApi::new(self.http.clone(), credential, settings.site).search_monitors("", 1).await?;
        Ok(())
    }
}
