use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::Value;
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::protocol::{
    CONTEXT_META, EVENTS_META, FAILURE_META, PluginConnection, PluginEvent, PluginFailure, PluginPermission,
    PluginPermissionGroup, ResolveAnswer, ResolveRequest, ToolDecision,
};
use tanuki::schema::JsonObject;
use tanuki::schema::permission::{Decision, PermissionGroup};
use tanuki::tool::{ResolvedCall, ToolImage, ToolOutput, ToolSpec, Toolset};
use tanuki::turn::McpServer;

use crate::hosted::definition::specify;
use crate::hosted::events::About;
use crate::hosted::fields::Fields;
use crate::hosted::host::{HostError, PluginRefusal, QUESTION_LIMIT, WORK_LIMIT};
use crate::hosted::plugin::HostedPlugin;
use crate::mcp::{Called, call_tool, list_tools};

#[derive(Debug, thiserror::Error, Failure)]
pub enum HostedToolError {
    #[error("it was done, but {plugin} reported it with an event that can't be recorded: {reason}")]
    #[failure(permanent, name = "PluginEventError")]
    Event { plugin: String, reason: String },
    #[error("the plugin's tools take an object")]
    #[failure(permanent, name = "PluginArgumentsError")]
    Arguments,
    #[error("{plugin} named a permission that isn't its own: {name:?}")]
    #[failure(permanent, unwritten, name = "PluginPermissionError")]
    Permission { plugin: String, name: String },
    #[error("{plugin} describes the arguments of {tool} wrongly: {reason}")]
    #[failure(permanent, unwritten, name = "PluginSchemaError")]
    Schema { plugin: String, tool: String, reason: String },
}

pub struct HostedTools {
    plugin: HostedPlugin,
    connection: Option<PluginConnection>,
    server: McpServer,
    specs: Vec<ToolSpec>,
}

impl HostedTools {
    pub async fn open(
        plugin: &HostedPlugin,
        connection: Option<PluginConnection>,
        offered: Option<&[String]>,
    ) -> Result<Self> {
        let server = plugin.program.tools();
        let is_offered = |name: &str| offered.is_none_or(|offered| offered.iter().any(|tool| tool == name));
        let specs = list_tools(&server)
            .await?
            .into_iter()
            .filter_map(|tool| {
                let declared = plugin.definition.tool(&tool.name)?;
                let wanted = declared.permission.server.is_none() && is_offered(&declared.permission.name);
                let described = tool.description.as_deref().unwrap_or_default();
                let schema = Value::Object(Arc::unwrap_or_clone(tool.input_schema));
                wanted.then(|| specify(declared, described, schema))
            })
            .collect();

        Ok(Self { plugin: plugin.clone(), connection, server, specs })
    }

    async fn record(&self, context: &ToolContext, events: Value) -> Result {
        let refused = |reason: String| HostedToolError::Event { plugin: self.name(), reason };
        let events: Vec<PluginEvent> =
            serde_json::from_value(events).map_err(|error| refused(error.to_string()))?;
        let about = About {
            bot_id: Some(context.bot.id),
            connection_id: self.connection.as_ref().map(|connection| connection.id),
        };

        self.plugin.record(&context.events, events, about).await.map_err(|error| match error.internal() {
            true => error,
            false => refused(error.to_string()).into(),
        })
    }

    fn name(&self) -> String {
        self.plugin.label().to_owned()
    }
}

#[async_trait]
impl Toolset for HostedTools {
    fn plugin(&self) -> &'static str {
        self.plugin.label()
    }

    fn specs(&self) -> &[ToolSpec] {
        &self.specs
    }

    async fn call(&self, context: &ToolContext, name: &str, arguments: Value) -> Result<ToolOutput> {
        let Value::Object(arguments) = arguments else {
            return Err(HostedToolError::Arguments.into());
        };

        let (sent, _) = self.plugin.describe_call(context, self.connection.clone(), false, WORK_LIMIT)?;
        let meta = JsonObject::from_iter([(CONTEXT_META.to_owned(), serde_json::to_value(sent)?)]);
        context.events.db().release().await?;

        let result = match call_tool(&self.server, name, arguments, meta).await {
            Called::Answered(result) => *result,
            Called::Unsent(reason) => {
                return Err(HostError::Unavailable { plugin: self.name(), reason }.into());
            }
            Called::Refused(message) => {
                return Err(PluginRefusal(PluginFailure { message, ..PluginFailure::default() }).into());
            }
            Called::Lost => return Err(HostError::Lost { plugin: self.name() }.into()),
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

    async fn resolve(
        &self,
        context: &ToolContext,
        name: &str,
        arguments: Value,
    ) -> Result<Option<ResolvedCall>> {
        let Some(tool) = self.plugin.definition.tool(name).filter(|tool| tool.resolves) else {
            return Ok(None);
        };
        let Value::Object(arguments) = arguments else {
            return Err(HostedToolError::Arguments.into());
        };

        if let Some(offered) = self.specs.iter().find(|spec| spec.name == name) {
            Fields::new(&offered.input_schema)
                .map_err(|reason| HostedToolError::Schema {
                    plugin: self.name(),
                    tool: name.to_owned(),
                    reason,
                })?
                .check(&arguments)?;
        }

        let (described, _) =
            self.plugin.describe_call(context, self.connection.clone(), false, QUESTION_LIMIT)?;
        let question = ResolveRequest { context: described, tool: name.to_owned(), arguments };
        context.events.db().release().await?;

        let ResolveAnswer { resolved } =
            self.plugin.program.require("resolve", &question, QUESTION_LIMIT).await?;
        let Some(resolved) = resolved else {
            return Ok(None);
        };
        let permission = match resolved.permission {
            Some(permission) => read_permission(self.plugin.label(), permission)?,
            None => tool.permission.clone(),
        };

        Ok(Some(ResolvedCall { permission, arguments: resolved.arguments }))
    }
}

pub fn read_permission(plugin: &str, given: PluginPermission) -> Result<ToolPermission> {
    let own = |name: String| {
        let refused = HostedToolError::Permission { plugin: plugin.to_owned(), name: name.clone() };
        let is_own = name.strip_prefix(plugin).is_some_and(|rest| rest.starts_with('.'));
        name.parse().ok().filter(|_| is_own).ok_or(refused)
    };
    let group = match given.group {
        Some(PluginPermissionGroup { name, at_most }) => {
            Some(PermissionGroup { name: own(name)?, at_most: read_decision(at_most) })
        }
        None => None,
    };

    Ok(ToolPermission {
        name: own(given.name)?,
        external_write: given.external_write && !given.read_only,
        read_only: given.read_only,
        group,
        ..ToolPermission::new(plugin, given.description)
    })
}

fn read_decision(decision: ToolDecision) -> Decision {
    match decision {
        ToolDecision::Allow => Decision::Allow,
        ToolDecision::Approval => Decision::Approval,
        ToolDecision::Deny => Decision::Deny,
    }
}

pub fn show_decision(decision: Decision) -> ToolDecision {
    match decision {
        Decision::Allow => ToolDecision::Allow,
        Decision::Approval => ToolDecision::Approval,
        Decision::Deny => ToolDecision::Deny,
    }
}

fn output(result: &CallToolResult) -> Result<ToolOutput> {
    let image = result.content.iter().find_map(ContentBlock::as_image);
    let text = text(result);

    match (image, &result.structured_content) {
        (Some(image), _) if text.is_empty() => {
            let data = BASE64_STANDARD.decode(&image.data).map_err(Unexpected::new)?;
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
