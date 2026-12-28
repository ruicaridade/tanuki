use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::redirect::Policy;
use rmcp::model::{
    CallToolRequest, CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, ClientRequest,
    ContentBlock, Implementation, ProtocolVersion, RequestMetaObject, ResourceContents, ServerResult,
    Tool as McpTool,
};
use rmcp::service::{PeerRequestOptions, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceError, ServiceExt};
use serde_json::json;
use tanuki_protocol::CALL_ID_META;
use tanuki_provider::{Image, ImageType, ToolAnnotations, ToolCall, ToolContent, ToolDefinition};
use tokio::time::timeout;

use super::tool::{Tool, ToolError};
use crate::channel::{Channel, ChannelError};
use crate::harness::error::AgentError;

const CLIENT: &str = "tanuki-worker";
const LISTING_LIMIT: Duration = Duration::from_secs(30);
const NO_REASON: &str = "the MCP tool reported an error";

type Connection = RunningService<RoleClient, ClientConfig>;

struct CoreTool {
    tool: McpTool,
    connection: Arc<Connection>,
}

pub async fn core_tools(channel: &Channel) -> Result<Vec<Arc<dyn Tool>>, AgentError> {
    let connection = Arc::new(connect(channel).await?);
    if connection.peer_info().is_none_or(|server| server.capabilities.tools.is_none()) {
        return Ok(Vec::new());
    }

    let listed = timeout(LISTING_LIMIT, connection.list_all_tools())
        .await
        .unwrap_or(Err(ServiceError::Timeout { timeout: LISTING_LIMIT }))
        .map_err(Box::new)?;

    let named = listed.into_iter().filter(|tool| !tool.name.is_empty());
    Ok(named.map(|tool| Arc::new(CoreTool { tool, connection: connection.clone() }) as _).collect())
}

async fn connect(channel: &Channel) -> Result<Connection, AgentError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .build()
        .map_err(ChannelError::Client)?;
    let address = StreamableHttpClientTransportConfig::with_uri(channel.mcp_url())
        .auth_header(&channel.assignment().tools_token);
    let about = Implementation::new(CLIENT, env!("CARGO_PKG_VERSION"));

    let connection = ClientConfig::new(ClientCapabilities::default(), about)
        .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE)
        .serve(StreamableHttpClientTransport::with_client(client, address))
        .await
        .map_err(Box::new)?;
    Ok(connection)
}

impl CoreTool {
    async fn ask(&self, call: &ToolCall) -> Result<CallToolResult, ServiceError> {
        let mut meta = RequestMetaObject::new();
        meta.insert(CALL_ID_META.to_owned(), call.id.as_str().into());
        let mut wanted =
            CallToolRequestParams::new(self.tool.name.clone()).with_arguments(call.arguments.clone());
        wanted.meta = Some(meta);

        let request = ClientRequest::CallToolRequest(CallToolRequest::new(wanted));
        let options = PeerRequestOptions::no_options();
        let answer = self.connection.send_cancellable_request(request, options).await?;

        match answer.await_response().await? {
            ServerResult::CallToolResult(result) => Ok(result),
            _ => Err(ServiceError::UnexpectedResponse),
        }
    }
}

#[async_trait]
impl Tool for CoreTool {
    fn definition(&self) -> ToolDefinition {
        let hints = self.tool.annotations.clone();

        ToolDefinition {
            name: self.tool.name.to_string(),
            description: self.tool.description.as_deref().unwrap_or_default().to_owned(),
            parameters: self.tool.schema_as_json_value(),
            annotations: hints.map_or_else(ToolAnnotations::default, |hints| ToolAnnotations {
                title: hints.title,
                read_only_hint: hints.read_only_hint,
                destructive_hint: hints.destructive_hint,
                idempotent_hint: hints.idempotent_hint,
                open_world_hint: hints.open_world_hint,
            }),
        }
    }

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError> {
        let result = self.ask(call).await.map_err(|error| {
            let reason = format!("MCP tool '{}' request failed: {error}", self.tool.name);
            match error {
                ServiceError::McpError(_) => ToolError::Told(reason),
                _ => ToolError::CutOff(reason),
            }
        })?;

        let is_error = result.is_error == Some(true);
        if let Some(value) = &result.structured_content
            && self.tool.output_schema.is_some()
            && !is_error
        {
            return Ok(vec![ToolContent::Json { value: value.clone() }]);
        }

        let content = shown(result);
        if is_error { Err(ToolError::Reported(content)) } else { Ok(content) }
    }
}

fn shown(result: CallToolResult) -> Vec<ToolContent> {
    let mut content: Vec<_> = result.content.iter().map(block).collect();

    if let Some(value) = result.structured_content {
        let repeated = ToolContent::text(value.to_string());
        let value = ToolContent::Json { value };

        match content.iter_mut().find(|content| **content == repeated) {
            Some(repeated) => *repeated = value,
            None => content.insert(0, value),
        }
    }

    if content.is_empty() {
        let is_error = result.is_error == Some(true);
        content.push(ToolContent::text(if is_error { NO_REASON } else { "" }));
    }
    content
}

fn block(block: &ContentBlock) -> ToolContent {
    let image = match block {
        ContentBlock::Text(text) => return ToolContent::text(&text.text),
        ContentBlock::Image(image) => Some((&image.mime_type, &image.data)),
        ContentBlock::Resource(resource) => match &resource.resource {
            ResourceContents::BlobResourceContents { mime_type: Some(mime_type), blob, .. } => {
                Some((mime_type, blob))
            }
            _ => None,
        },
        _ => None,
    };
    let image =
        image.and_then(|(mime_type, data)| Some(Image::base64(ImageType::from_mime(mime_type)?, data)));

    image.map_or_else(|| ToolContent::Json { value: json!(block) }, ToolContent::Image)
}
