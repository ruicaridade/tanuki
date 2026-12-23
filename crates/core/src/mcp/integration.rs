use async_trait::async_trait;
use garde::Validate;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::Result;
use tanuki::hooks::Owner;
use tanuki::plugin::{ActiveConnection, Integration, NoSettings, Plugin, plugin};
use tanuki::schema::mcp::McpDeployment;
use tanuki::schema::permission::ToolPermission;
use tanuki::scope::Scope;
use tanuki::tool::ToolContext;
use tanuki::turn::{McpServer, PluginTurn, ServerToken};
use url::Url;

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct McpCredential {
    #[garde(custom(present))]
    #[schemars(with = "String", length(min = 1), extend("format" = "password", "writeOnly" = true))]
    token: SecretString,
    #[garde(skip)]
    #[schemars(with = "String", length(min = 1), extend("format" = "uri"))]
    audience: Url,
}

fn present(token: &SecretString, (): &()) -> garde::Result {
    if token.expose_secret().is_empty() { Err(garde::Error::new("can't be empty")) } else { Ok(()) }
}

#[plugin(roles(Integration))]
pub struct DeployedServer {
    pub deployment: McpDeployment,
}

impl Owner for DeployedServer {
    fn name(&self) -> &str {
        &self.deployment.name
    }
}

#[async_trait]
impl Plugin for DeployedServer {
    fn permissions(&self) -> Vec<ToolPermission> {
        let declared = self.deployment.tools.iter();

        declared
            .map(|tool| ToolPermission {
                level: tool.level,
                default: tool.default,
                constraints: tool.constraints.clone(),
                enforced: tool.enforced.clone(),
                arguments: tool.arguments.clone(),
                ..ToolPermission::upstream(self.name(), &tool.name, tool.description.clone())
            })
            .collect()
    }
}

#[async_trait]
impl Integration for DeployedServer {
    type Credential = McpCredential;
    type Settings = NoSettings;
    type BotSettings = NoSettings;

    fn description(&self) -> String {
        format!("MCP tools served by {}", self.deployment.url)
    }

    async fn integrate(
        &self,
        _scope: &Scope,
        _context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        if connection.credential.audience != self.deployment.url {
            return Ok(PluginTurn::default());
        }

        let server = McpServer::new(self.deployment.url.clone(), self.name());
        Ok(PluginTurn::default()
            .server(McpServer { token: ServerToken::Fixed(connection.credential.token), ..server }))
    }
}
