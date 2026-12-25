mod answers;
mod apps;
mod catalog;
mod client;
mod connection;
mod errors;
mod events;
mod routes;
mod rules;
mod schema;
mod tools;

use std::sync::LazyLock;
use std::time::Duration;

use include_dir::{Dir, include_dir};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder};
use serde_json::json;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::tool::ToolSpec;
use url::Url;

use crate::client::ComposioServer;
use crate::connection::ComposioCredential;
use crate::rules::Rules;
use crate::tools::ComposioTool;

const NAME: &str = "composio";
const ENDPOINT: &str = "https://connect.composio.dev/mcp";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin("composio", roles(Integration))]
pub struct Composio {
    server: Arc<ComposioServer>,
}

impl Composio {
    pub fn at(http: ClientBuilder, endpoint: Url) -> Result<Self> {
        let http = http.redirect(Policy::none()).build()?;
        Ok(Self { server: Arc::new(ComposioServer::new(http, endpoint)?) })
    }
}

impl Load for Composio {
    fn load() -> Result<Self> {
        let endpoint = Url::parse(ENDPOINT).expect("a valid address");
        Self::at(Client::builder().connect_timeout(CONNECT_TIMEOUT), endpoint)
    }
}

#[async_trait]
impl Plugin for Composio {
    fn permissions(&self) -> Vec<ToolPermission> {
        ComposioTool::permissions()
    }

    fn open_permission(&self, name: &str) -> Option<ToolPermission> {
        catalog::permission(name)
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        vec![ComposioTool::declared()]
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(self.server.clone());
        Ok(())
    }
}

#[async_trait]
impl Integration for Composio {
    type Credential = ComposioCredential;
    type Settings = NoSettings;
    type BotSettings = NoSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "The apps a person connected in Composio, such as Gmail or Notion, each under its own rules"
            .to_owned()
    }

    async fn check_connection(&self, credential: ComposioCredential, _settings: NoSettings) -> Result {
        self.server.open(credential).check().await
    }

    async fn integrate(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        let apps = Rules::read(scope.db(), context.bot.id).await?.usable_apps();
        let instructions = PROMPTS.render("composio.md.j2", json!({ "apps": apps }))?;
        let api = self.server.open(connection.credential);

        Ok(PluginTurn::default().tool(Arc::new(ComposioTool::new(api))).instructions(instructions))
    }
}
