use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use tanuki::Result;
use tanuki::checkpoints::Journal;
use tanuki::schema::mcp::{CallId, McpCall, McpRequest, McpResponse};
use tanuki::turn::ToolServer;

use crate::mcp::Toolbox;
use crate::mcp::executor::ToolRun;
use crate::policy::TurnControl;

const PROTOCOLS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMETERS: i32 = -32602;

pub struct TurnToolServer {
    pub toolbox: Toolbox,
    pub journal: Arc<Journal>,
    pub control: Option<Arc<TurnControl>>,
}

pub fn handshake(request: &McpRequest) -> Result<Option<McpResponse>> {
    let result = match request.method.as_str() {
        "initialize" => {
            let asked = request.params.get("protocolVersion").and_then(Value::as_str);
            let version = PROTOCOLS.into_iter().find(|known| asked == Some(known)).unwrap_or(PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "tanuki", "version": "1.0" },
            })
        }
        "ping" => json!({}),
        _ => return Ok(None),
    };

    Ok(Some(McpResponse::success(request.id.clone(), result)?))
}

pub fn unknown_tool(request: &McpRequest) -> McpResponse {
    McpResponse::failure(request.id.clone(), INVALID_PARAMETERS, "Unknown tool")
}

impl Toolbox {
    pub fn describe(&self, request: &McpRequest) -> Result<McpResponse> {
        if request.method != "tools/list" {
            return Ok(McpResponse::failure(request.id.clone(), METHOD_NOT_FOUND, "Method not found"));
        }

        Ok(McpResponse::success(request.id.clone(), json!({ "tools": self.definitions() }))?)
    }
}

impl TurnToolServer {
    pub async fn call(&self, request: &McpRequest) -> Result<McpResponse> {
        let Ok(call) = serde_json::from_value::<McpCall>(request.params.clone().into()) else {
            let reason = "Invalid parameters";
            return Ok(McpResponse::failure(request.id.clone(), INVALID_PARAMETERS, reason));
        };
        let Some(tool) = self.toolbox.find(&call.name) else {
            return Ok(unknown_tool(request));
        };

        let call_id = match (call.call_id(), &request.id) {
            (Some(call_id), _) => call_id.to_owned(),
            (None, id) => id.as_ref().map(ToString::to_string).unwrap_or_default(),
        };
        let Ok(call_id) = call_id.parse::<CallId>() else {
            let reason = "Invalid call ID";
            return Ok(McpResponse::failure(request.id.clone(), INVALID_PARAMETERS, reason));
        };
        let result =
            ToolRun { tool, name: &call.name, server: self, call_id }.perform(call.arguments).await?;

        Ok(McpResponse::success(request.id.clone(), result)?)
    }
}

#[async_trait]
impl ToolServer for TurnToolServer {
    async fn answer(&self, request: McpRequest) -> Result<Option<McpResponse>> {
        if request.id.is_none() {
            return Ok(None);
        }

        if let Some(ready) = handshake(&request)? {
            return Ok(Some(ready));
        }

        match request.method.as_str() {
            "tools/call" => self.call(&request).await.map(Some),
            _ => self.toolbox.describe(&request).map(Some),
        }
    }
}
