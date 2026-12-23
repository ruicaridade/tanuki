use std::collections::BTreeSet;

use reqwest::redirect::Policy;
use rig_core::completion::ToolDefinition;
use rig_core::message::ToolName;
use rig_core::tool::{ToolExecutionError, ToolOutput};
use rig_rmcp::{McpClientError, McpConnection, client_config, mcp_result_output};
use rmcp::model::{CallToolRequestParams, RequestMetaObject};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{ServiceError, ServiceExt};
use serde_json::{Map, Value};
use tanuki_protocol::CALL_ID_META;

use super::ToolAnswer;
use crate::channel::{Channel, ChannelError};
use crate::harnesses::pydantic_ai::error::AgentError;

const CLIENT: &str = "tanuki-worker";

pub struct Managed {
    connection: McpConnection,
    definitions: Vec<ToolDefinition>,
    names: BTreeSet<String>,
}

impl Managed {
    pub async fn connect(channel: &Channel) -> Result<Self, AgentError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .map_err(ChannelError::Client)?;
        let address = StreamableHttpClientTransportConfig::with_uri(channel.mcp_url())
            .auth_header(&channel.assignment().lease);

        let service = client_config(CLIENT, env!("CARGO_PKG_VERSION"))
            .serve(StreamableHttpClientTransport::with_client(client, address))
            .await
            .map_err(|error| Box::new(McpClientError::from(error)))?;
        let connection = McpConnection::new(service);

        let definitions: Vec<ToolDefinition> = connection
            .tools()
            .await
            .map_err(Box::new)?
            .iter()
            .filter_map(|tool| definition(tool.definition()))
            .collect();
        let names = definitions
            .iter()
            .map(|definition| definition.name.as_str().to_owned())
            .collect();

        Ok(Self {
            connection,
            definitions,
            names,
        })
    }

    pub fn definitions(&self) -> &[ToolDefinition] {
        &self.definitions
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub async fn call(
        &self,
        name: &str,
        call: &str,
        arguments: Map<String, Value>,
    ) -> Result<ToolAnswer, AgentError> {
        let mut parameters = CallToolRequestParams::new(name.to_owned()).with_arguments(arguments);
        let mut meta = RequestMetaObject::new();
        meta.insert(CALL_ID_META.to_owned(), call.into());
        parameters.meta = Some(meta);

        match self.connection.peer().call_tool(parameters).await {
            Ok(result) => {
                let output = mcp_result_output(&result);
                Ok(if result.is_error == Some(true) {
                    output.and_then(failed)
                } else {
                    output
                })
            }
            Err(ServiceError::McpError(error)) => Ok(Err(ToolExecutionError::other(error.message))),
            Err(error) => Err(Box::new(error).into()),
        }
    }
}

fn definition(tool: &rmcp::model::Tool) -> Option<ToolDefinition> {
    Some(ToolDefinition::new(
        ToolName::new(tool.name.to_string()).ok()?,
        tool.description.as_deref().unwrap_or_default(),
        tool.schema_as_json_value(),
    ))
}

fn failed(output: ToolOutput) -> ToolAnswer {
    Err(ToolExecutionError::other(output.render()).with_model_output(output))
}
