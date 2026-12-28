use secrecy::{ExposeSecret, SecretString};
use tanuki::prelude::*;
use tanuki::protocol::{
    OfferedServer, PluginConnection, PluginContext, TokenAnswer, TokenRequest, TurnOffer,
};
use tanuki::tracing::warn;
use tanuki::turn::{McpServer, ServerToken, TokenIssuer};

use crate::hosted::access::Grant;
use crate::hosted::host::{HostError, Program, QUESTION_LIMIT, WORK_LIMIT};
use crate::hosted::plugin::HostedPlugin;
use crate::hosted::tools::HostedTools;

struct HostedToken {
    program: Arc<Program>,
    context: PluginContext,
    grant: Grant,
    server: String,
}

impl HostedPlugin {
    pub async fn join(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: Option<PluginConnection>,
    ) -> Result<PluginTurn> {
        scope.db().release().await?;

        match self.open(context, connection).await {
            Ok(turn) => Ok(turn),
            Err(error) if error.internal() => Err(error),
            Err(error) => {
                let plugin = self.label();
                warn!(plugin, ?error, "a plugin didn't join a turn");
                Ok(PluginTurn::default().instructions(format!(
                    "## {plugin}\nYour {plugin} tools are unavailable this turn, because the plugin doesn't \
                    answer. Say so if someone needs them."
                )))
            }
        }
    }

    async fn open(&self, context: &ToolContext, connection: Option<PluginConnection>) -> Result<PluginTurn> {
        let (described, grant) = self.describe_call(context, connection.clone(), true, WORK_LIMIT)?;
        let offer: Option<TurnOffer> = self.program.ask("turn", &described, WORK_LIMIT).await?;
        let TurnOffer { instructions, tools, servers } = offer.unwrap_or_default();
        let toolset = HostedTools::open(self, connection, tools.as_deref()).await?;

        let servers = servers.into_iter().map(|OfferedServer { name, url, read_prefixes }| McpServer {
            token: ServerToken::Issued(Arc::new(HostedToken {
                program: self.program.clone(),
                context: described.clone(),
                grant: grant.clone(),
                server: name.clone(),
            })),
            read_prefixes,
            ..McpServer::new(url, name)
        });
        let servers = servers.collect();

        Ok(PluginTurn { instructions, servers, ..PluginTurn::default() }.tool(Arc::new(toolset)))
    }
}

impl HostedToken {
    async fn ask(&self, refused: Option<&SecretString>) -> Result<Option<TokenAnswer>> {
        let core = Some(self.program.core(QUESTION_LIMIT, self.grant.clone())?);
        let request = TokenRequest {
            context: PluginContext { core, ..self.context.clone() },
            server: self.server.clone(),
            refused: refused.map(|token| token.expose_secret().to_owned()),
        };
        self.program.ask("token", &request, QUESTION_LIMIT).await
    }
}

#[async_trait]
impl TokenIssuer for HostedToken {
    async fn issue(&self) -> Result<SecretString> {
        let unreadable = || HostError::Unreadable { plugin: self.program.plugin.to_owned() };
        let token = self.ask(None).await?.and_then(|answer| answer.token);
        Ok(token.ok_or_else(unreadable)?.into())
    }

    async fn forget(&self, refused: &SecretString) {
        if let Err(error) = self.ask(Some(refused)).await {
            warn!(plugin = self.program.plugin, ?error, "a plugin didn't replace a refused token");
        }
    }
}
