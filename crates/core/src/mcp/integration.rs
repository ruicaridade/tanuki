use garde::Validate;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::schema::mcp::McpDeployment;
use tanuki::turn::{McpServer, ServerToken};
use url::Url;

#[plugin(roles(Integration))]
pub struct McpIntegration {
    deployment: McpDeployment,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct McpCredential {
    #[garde(custom(present))]
    #[schemars(with = "String", length(min = 1), extend("format" = "password", "writeOnly" = true))]
    pub token: SecretString,
    #[garde(skip)]
    #[schemars(with = "String", extend("format" = "uri"))]
    pub audience: Url,
}

fn present(token: &SecretString, (): &()) -> garde::Result {
    if token.expose_secret().is_empty() { Err(garde::Error::new("must not be empty")) } else { Ok(()) }
}

impl McpIntegration {
    pub fn new(deployment: McpDeployment) -> Self {
        Self { deployment }
    }
}

impl Owner for McpIntegration {
    fn name(&self) -> &str {
        &self.deployment.name
    }
}

#[async_trait]
impl Plugin for McpIntegration {
    fn permissions(&self) -> Vec<ToolPermission> {
        let declared = self.deployment.tools.iter().map(|tool| ToolPermission {
            level: tool.level,
            read_only: tool.read_only,
            default: tool.default,
            constraints: tool.constraints.clone(),
            enforced: tool.enforced.clone(),
            arguments: tool.arguments.clone(),
            ..ToolPermission::upstream(self.name(), &tool.name, tool.description.clone())
        });
        declared.collect()
    }
}

#[async_trait]
impl Integration for McpIntegration {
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
        let McpCredential { token, audience } = connection.credential;

        if audience != self.deployment.url {
            return Ok(PluginTurn::default());
        }

        let server = McpServer::new(self.deployment.url.as_str(), self.name());
        Ok(PluginTurn::default().server(McpServer { token: ServerToken::Fixed(token), ..server }))
    }
}
