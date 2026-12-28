use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::Value;
use tanuki::prelude::*;
use tanuki::protocol::{CONTEXT_META, EVENTS_META, FAILURE_META, PluginContext, PluginEvent, PluginFailure};
use tanuki::schema::JsonObject;
use tanuki::tool::{ToolImage, ToolOutput, ToolScope, ToolSpec, Toolset};
use tanuki::turn::McpServer;

use crate::hosted::host::{HostError, PluginRefusal};
use crate::hosted::manifest::Definition;
use crate::mcp::{Called, call_tool, list_tools};

#[derive(Debug, thiserror::Error, Failure)]
pub enum HostedToolError {
    #[error("it was done, but {plugin} reported it with an event that can't be recorded: {reason}")]
    #[failure(permanent, name = "PluginEventError")]
    Event { plugin: String, reason: String },
    #[error("the plugin's tools take an object")]
    #[failure(permanent, name = "PluginArgumentsError")]
    Arguments,
}

pub struct HostedTools {
    definition: &'static Definition,
    context: PluginContext,
    server: McpServer,
    specs: Vec<ToolSpec>,
}

impl HostedTools {
    pub async fn open(
        definition: &'static Definition,
        context: PluginContext,
        server: McpServer,
        offered: Option<&[String]>,
    ) -> Result<Self> {
        let is_offered = |name: &str| offered.is_none_or(|offered| offered.iter().any(|tool| tool == name));
        let specs = list_tools(&server)
            .await?
            .into_iter()
            .filter_map(|tool| {
                let declared = definition.tool(&tool.name)?;
                let wanted = declared.server.is_none() && is_offered(&declared.name);
                let described = tool.description.as_deref().unwrap_or_default();
                let schema = Value::Object(Arc::unwrap_or_clone(tool.input_schema));
                wanted.then(|| describe(declared, described, schema))
            })
            .collect();

        Ok(Self { definition, context, server, specs })
    }

    async fn record(&self, context: &ToolContext, events: Value) -> Result {
        let plugin = self.definition.name();
        let refused = |reason: String| HostedToolError::Event { plugin: plugin.to_owned(), reason };
        let events: Vec<PluginEvent> =
            serde_json::from_value(events).map_err(|error| refused(error.to_string()))?;
        let connection_id = self.context.connection.as_ref().map(|connection| connection.id);

        for event in events {
            let unknown = || refused(format!("{:?} isn't in its manifest", event.event_type));
            let kind = self.definition.kind(&event.event_type).ok_or_else(unknown)?;
            let occurrence = kind
                .occurrence(event, context.bot.id, connection_id)
                .map_err(|error| refused(error.to_string()))?;
            context.events.emit(occurrence).await?;
        }

        Ok(())
    }
}

#[async_trait]
impl Toolset for HostedTools {
    fn plugin(&self) -> &'static str {
        self.definition.name()
    }

    fn specs(&self) -> &[ToolSpec] {
        &self.specs
    }

    async fn call(&self, context: &ToolContext, name: &str, arguments: Value) -> Result<ToolOutput> {
        let Value::Object(arguments) = arguments else {
            return Err(HostedToolError::Arguments.into());
        };

        let sent = PluginContext { operation_id: context.operation_id, ..self.context.clone() };
        let meta = JsonObject::from_iter([(CONTEXT_META.to_owned(), serde_json::to_value(sent)?)]);
        let plugin = || self.definition.name().to_owned();

        let result = match call_tool(&self.server, name, arguments, meta).await {
            Called::Answered(result) => *result,
            Called::Unsent(reason) => return Err(HostError::Unavailable { plugin: plugin(), reason }.into()),
            Called::Refused(message) => {
                return Err(PluginRefusal(PluginFailure { message, ..PluginFailure::default() }).into());
            }
            Called::Lost => return Err(HostError::Lost { plugin: plugin() }.into()),
        };
        let mut meta = result.meta.clone().map(|meta| meta.0).unwrap_or_default();

        if let Some(events) = meta.remove(EVENTS_META) {
            self.record(context, events).await?;
        }

        if result.is_error.unwrap_or_default() {
            let failure = meta.remove(FAILURE_META).and_then(|failure| serde_json::from_value(failure).ok());
            let failure = failure
                .unwrap_or_else(|| PluginFailure { message: text(&result), ..PluginFailure::default() });
            return Err(PluginRefusal(failure).into());
        }

        output(&result)
    }
}

fn describe(declared: &'static ToolPermission, described: &str, input_schema: Value) -> ToolSpec {
    let description = if declared.description.is_empty() { described } else { &declared.description };

    ToolSpec {
        name: &declared.name,
        previous_name: None,
        description: description.to_owned(),
        scope: ToolScope::Always,
        level: declared.level,
        external_write: declared.external_write,
        read_only: declared.read_only,
        confirm: declared.confirm,
        opt_in: false,
        requires_workspace: false,
        input_schema,
        output_schema: || Value::Bool(true),
    }
}

fn output(result: &CallToolResult) -> Result<ToolOutput> {
    let image = result.content.iter().find_map(ContentBlock::as_image);
    let text = text(result);

    match (image, &result.structured_content) {
        (Some(image), _) if text.is_empty() => {
            let data = BASE64_STANDARD.decode(&image.data).map_err(tanuki::error::Unexpected::new)?;
            Ok(ToolOutput::Image(ToolImage { data, media_type: image.mime_type.clone() }))
        }
        (_, Some(structured)) if text.is_empty() => Ok(ToolOutput::Text(structured.to_string())),
        _ => Ok(ToolOutput::Text(text)),
    }
}

fn text(result: &CallToolResult) -> String {
    let texts = result.content.iter().filter_map(ContentBlock::as_text).map(|text| text.text.as_str());
    texts.collect::<Vec<_>>().join("\n")
}
