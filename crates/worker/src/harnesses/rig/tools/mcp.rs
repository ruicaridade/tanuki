use reqwest::redirect::Policy;
use rig_agent::tool::ToolSet;
use rig_core::tool::DynamicTool;
use rig_rmcp::{McpClientError, McpConnection, client_config};
use rmcp::ServiceExt;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;

use crate::channel::{Channel, ChannelError};
use crate::harnesses::rig::error::AgentError;

const CLIENT: &str = "tanuki-worker";

pub async fn core_tools(channel: &Channel) -> Result<ToolSet, AgentError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .build()
        .map_err(ChannelError::Client)?;
    let address = StreamableHttpClientTransportConfig::with_uri(channel.mcp_url())
        .auth_header(&channel.assignment().tools_token);

    let service = client_config(CLIENT, env!("CARGO_PKG_VERSION"))
        .serve(StreamableHttpClientTransport::with_client(client, address))
        .await
        .map_err(|error| Box::new(McpClientError::from(error)))?;
    let tools = McpConnection::new(service).tools().await.map_err(Box::new)?;

    let mut set = ToolSet::default();
    for tool in tools {
        if let Ok(tool) = DynamicTool::try_from(tool.with_timeout(None)) {
            set.add_dynamic_tool(tool);
        }
    }
    Ok(set)
}
