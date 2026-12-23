use tanuki::prelude::*;
use tanuki::schema::connection::{
    BotConnectionDetail, BotConnectionUpdate, ConnectionBuilderAssign, ConnectionBuilderBot,
    ConnectionBuilderUnassign, ConnectionListItem, ConnectionTypeListItem,
};
use tanuki::services::{Access, Bots, Connections};

use crate::tools::require_bot;

#[derive(Service)]
pub struct ConnectionTool {
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    connections: Dep<dyn Connections>,
}

#[tools(grant = BotBuilder, external_write = false)]
impl ConnectionTool {
    #[tool(
        "List the services a bot can be connected to, with the settings each connection and each connected \
        bot takes. Only a Tanuki admin can."
    )]
    async fn list_connection_types(&self, context: &ToolContext) -> Result<Vec<ConnectionTypeListItem>> {
        self.require_admins(context).await?;
        Ok(self.connections.list_types())
    }

    #[tool(
        "List the connections Tanuki admins have set up, by service and name, with the bots using each. \
        Each connection carries its own access to the service, such as read-only or full. \
        Only a Tanuki admin can."
    )]
    async fn list_connections(&self, context: &ToolContext) -> Result<Vec<ConnectionListItem>> {
        self.require_admins(context).await?;
        self.connections.list().await
    }

    #[tool("List the services a bot is connected to, with the connection and settings it uses for each.")]
    async fn list_bot_connections(
        &self,
        context: &ToolContext,
        target: ConnectionBuilderBot,
    ) -> Result<Vec<BotConnectionDetail>> {
        let level = BotAccessLevel::Edit;
        let bot = require_bot(&*self.bots, &*self.access, context, &target.bot, level).await?;
        self.connections.list_for_bot(&bot).await
    }

    #[tool(
        "Connect a bot to a service through one of the connections from list_connections, replacing any \
        connection it already has to that service. Only a Tanuki admin can, and a person confirms each \
        call in Tanuki before it happens.",
        confirm
    )]
    async fn connect_bot(
        &self,
        context: &ToolContext,
        request: ConnectionBuilderAssign,
    ) -> Result<BotConnectionDetail> {
        self.require_admins(context).await?;
        let bot = self.bots.get(&request.bot).await?;
        let update = BotConnectionUpdate { connection: request.connection, settings: request.settings };
        self.connections.assign(&bot, &request.plugin, update, context.initiator_user_id).await
    }

    #[tool("Disconnect a bot from a service. Only a Tanuki admin can.")]
    async fn disconnect_bot(
        &self,
        context: &ToolContext,
        request: ConnectionBuilderUnassign,
    ) -> Result<Vec<BotConnectionDetail>> {
        self.require_admins(context).await?;
        let bot = self.bots.get(&request.bot).await?;
        self.connections.unassign(&bot, &request.plugin, context.initiator_user_id).await?;
        self.connections.list_for_bot(&bot).await
    }

    async fn require_admins(&self, context: &ToolContext) -> Result {
        for user_id in context.participants.all() {
            self.connections.require_admin(user_id).await?;
        }

        Ok(())
    }
}
