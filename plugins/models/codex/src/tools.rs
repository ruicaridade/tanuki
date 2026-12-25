use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use tanuki_provider::programs::Part;
use tanuki_provider::rig_core::completion::ToolDefinition;
use tanuki_provider::rig_core::message::{AssistantContent, ToolResult};

pub struct Tools {
    definitions: BTreeMap<String, Arc<ToolDefinition>>,
}

impl Tools {
    pub fn new(tools: &[Arc<ToolDefinition>]) -> Self {
        let definitions = tools.iter().enumerate().map(|(place, tool)| (alias(place, tool), tool.clone()));

        Self { definitions: definitions.collect() }
    }

    pub fn described(&self) -> Vec<Value> {
        self.definitions
            .iter()
            .map(|(alias, tool)| {
                json!({
                    "type": "function",
                    "name": alias,
                    "description": tool.description,
                    "inputSchema": tool.parameters,
                })
            })
            .collect()
    }

    pub fn read_call(&self, params: &Value) -> Option<(String, AssistantContent)> {
        let tool = self.definitions.get(params["tool"].as_str()?)?;
        let id = params["callId"].as_str()?.to_owned();
        let arguments = match &params["arguments"] {
            Value::Object(arguments) => arguments.clone(),
            Value::String(written) => serde_json::from_str(written).unwrap_or_default(),
            _ => Map::new(),
        };

        let call = AssistantContent::tool_call(&id, tool.name.clone(), arguments.into());
        Some((id, call))
    }
}

pub fn result(result: &ToolResult) -> Value {
    let items: Vec<_> = Part::of_result(result)
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => json!({ "type": "inputText", "text": text }),
            Part::Image { media_type, data } => {
                json!({ "type": "inputImage", "imageUrl": format!("data:{media_type};base64,{data}") })
            }
        })
        .collect();

    json!({ "contentItems": items, "success": !result.is_error })
}

fn alias(place: usize, tool: &ToolDefinition) -> String {
    let name = tool.name.as_str();
    let is_plain = |next: char| next.is_ascii_alphanumeric() || "_-".contains(next);

    if name.chars().all(is_plain) && !name.starts_with("mcp__") {
        return name.to_owned();
    }
    format!("tool_{place}_{}", name.replace(|next| !is_plain(next), "_"))
}
