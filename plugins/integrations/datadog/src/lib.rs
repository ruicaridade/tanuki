mod answers;
mod client;
mod connection;
mod errors;
mod moment;
mod schema;
mod summary;
mod tools;
mod trace;

use std::sync::LazyLock;
use std::time::Duration;

use include_dir::{Dir, include_dir};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder};
use serde_json::json;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::tool::ToolSpec;

use crate::client::DatadogApi;
use crate::connection::{DatadogBotSettings, DatadogCredential, DatadogSettings};
use crate::tools::DatadogTool;

const TIMEOUT: Duration = Duration::from_secs(30);

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin("datadog", roles(Integration))]
pub struct Datadog {
    http: Client,
}

impl Datadog {
    pub fn new(http: ClientBuilder) -> Result<Self> {
        Ok(Self { http: http.redirect(Policy::none()).build()? })
    }
}

impl Load for Datadog {
    fn load() -> Result<Self> {
        Self::new(Client::builder().timeout(TIMEOUT))
    }
}

#[async_trait]
impl Plugin for Datadog {
    fn permissions(&self) -> Vec<ToolPermission> {
        DatadogTool::permissions()
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        vec![DatadogTool::declared()]
    }
}

#[async_trait]
impl Integration for Datadog {
    type Credential = DatadogCredential;
    type Settings = DatadogSettings;
    type BotSettings = DatadogBotSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "Read-only Datadog: logs, APM spans and traces, metrics, monitors and Error Tracking issues"
            .to_owned()
    }

    fn credential_bound_fields(&self) -> &'static [&'static str] {
        &["site"]
    }

    async fn check_connection(&self, credential: DatadogCredential, settings: DatadogSettings) -> Result {
        DatadogApi::new(self.http.clone(), credential, settings.site).search_monitors("", 1).await?;
        Ok(())
    }

    async fn integrate(
        &self,
        _scope: &Scope,
        _context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        let ActiveConnection { credential, settings, bot_settings: defaults, .. } = connection;
        let instructions = PROMPTS.render(
            "datadog.md.j2",
            json!({ "site": settings.site, "service": defaults.service, "env": defaults.env }),
        )?;
        let api = DatadogApi::new(self.http.clone(), credential, settings.site);

        Ok(PluginTurn::default().tool(Arc::new(DatadogTool::new(api, defaults))).instructions(instructions))
    }
}
