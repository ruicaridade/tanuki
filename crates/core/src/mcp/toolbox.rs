use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, LazyLock};

use opentelemetry::metrics::Counter;
use opentelemetry::{KeyValue, global};
use tanuki::Result;
use tanuki::plugin::Plugin;
use tanuki::schema::JsonObject;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::mcp::{McpDefinition, McpResult};
use tanuki::schema::permission::{Decision, ToolPermission};
use tanuki::scope::Dep;
use tanuki::services::Access;
use tanuki::tool::{FurtherCheck, ResolvedCall, ToolContext, ToolOutput, Toolset};
use tanuki::tracing::field::Empty;
use tanuki::tracing::{Instrument, info_span};
use tanuki::turn::{McpServer, ToolRequirements};
use uuid::Uuid;

use crate::builtins::grants;
use crate::mcp::McpToolError;
use crate::mcp::gateway::{discover, forward};
use crate::policy::ToolUse;
use crate::telemetry::{API, METER};

static CALLS: LazyLock<Counter<u64>> = LazyLock::new(|| {
    global::meter(METER)
        .u64_counter("tanuki.tool.calls")
        .with_unit("{call}")
        .with_description("Authorized Tanuki tool invocations")
        .build()
});

#[derive(Clone)]
pub enum ToolLimit {
    Named { tools: BTreeSet<String>, level: BotAccessLevel },
    Task { changes: bool },
    Teammate,
}

pub struct ToolOffer {
    pub tools: Vec<Arc<dyn Toolset>>,
    pub servers: Vec<McpServer>,
    pub requirements: HashMap<String, ToolRequirements>,
}

pub enum ToolAnswer {
    Local(ToolOutput),
    Upstream(McpResult),
}

enum Target {
    Local(Arc<dyn Toolset>),
    Upstream(Arc<McpServer>),
}

pub struct BoundTool {
    pub plugin: Option<String>,
    pub permission: ToolPermission,
    pub requirements: ToolRequirements,
    pub definition: McpDefinition,
    previous_name: Option<&'static str>,
    binding: Option<BotConnectionVersion>,
    target: Target,
}

pub struct Toolbox {
    context: ToolContext,
    access: Dep<dyn Access>,
    policy: ControlUpdate,
    limit: Option<ToolLimit>,
    tools: Vec<BoundTool>,
}

impl Toolbox {
    pub fn new(
        context: ToolContext,
        access: Dep<dyn Access>,
        policy: ControlUpdate,
        limit: Option<ToolLimit>,
    ) -> Self {
        Self { context, access, policy, limit, tools: Vec::new() }
    }

    pub fn context(&self) -> &ToolContext {
        &self.context
    }

    pub fn find(&self, name: &str) -> Option<&BoundTool> {
        self.tools.iter().find(|tool| tool.answers_to(name))
    }

    pub fn definitions(&self) -> Vec<&McpDefinition> {
        self.tools.iter().map(|tool| &tool.definition).collect()
    }

    pub fn add_core(&mut self, toolsets: Vec<Arc<dyn Toolset>>) -> Result {
        for toolset in toolsets {
            let declared = toolset.specs().iter().map(|spec| spec.permission()).collect();
            let permissions = self.permitted(declared, None, None);
            self.add_local(&toolset, &Source { plugin: None, binding: None, permissions }, &HashMap::new())?;
        }

        Ok(())
    }

    pub async fn add_plugin(
        &mut self,
        plugin: &dyn Plugin,
        offer: ToolOffer,
        binding: Option<BotConnectionVersion>,
    ) -> Result {
        let permissions = self.permitted(plugin.permissions(), Some(plugin.name()), binding.as_ref());
        let source = Source { plugin: Some(plugin.name().to_owned()), binding, permissions };

        for toolset in &offer.tools {
            self.add_local(toolset, &source, &offer.requirements)?;
        }

        for server in offer.servers {
            self.add_upstream(server, &source, &offer.requirements).await?;
        }

        Ok(())
    }

    pub async fn require_access(&self, level: BotAccessLevel) -> Result {
        if level == BotAccessLevel::Use && !matches!(self.limit, Some(ToolLimit::Teammate)) {
            return Ok(());
        }

        for user_id in self.context.participants.all() {
            self.access.require(&self.context.bot, user_id, level).await?;
        }

        Ok(())
    }

    pub fn permits(&self, tool: &ToolUse<'_>) -> bool {
        !self.permitted(vec![tool.permission.clone()], tool.plugin, tool.binding).is_empty()
    }

    fn permitted(
        &self,
        declared: Vec<ToolPermission>,
        plugin: Option<&str>,
        binding: Option<&BotConnectionVersion>,
    ) -> Vec<ToolPermission> {
        let permitted = |permission: &ToolPermission| {
            let decision = self.policy.decide(plugin, permission, binding);

            match &self.limit {
                Some(limit) => limit.allows(plugin, permission, decision),
                None => decision != Decision::Deny,
            }
        };
        declared.into_iter().filter(permitted).collect()
    }

    fn add_local(
        &mut self,
        toolset: &Arc<dyn Toolset>,
        source: &Source,
        requirements: &HashMap<String, ToolRequirements>,
    ) -> Result {
        if toolset.grant().is_some_and(|grant| !grants(&self.context.bot).contains(&grant)) {
            return Ok(());
        }

        for spec in toolset.specs() {
            let Some(permission) = source.permission(spec.name).filter(|found| found.server.is_none()) else {
                continue;
            };

            if !spec.offered(toolset.plugin(), &self.context) {
                continue;
            }

            let weakened = permission.level < spec.level
                || (spec.external_write && !permission.external_write)
                || (permission.read_only && !spec.read_only)
                || (spec.confirm && !permission.confirm);

            if weakened {
                let reason = format!("Permission weakens tool declaration for {}", spec.name);
                return Err(McpToolError::Definition { reason }.into());
            }

            let definition = McpDefinition {
                name: spec.name.to_owned(),
                description: spec.description.clone(),
                input_schema: spec.input_schema.clone(),
            };
            let target = Target::Local(toolset.clone());
            let tool = source.bind(definition, permission.clone(), requirements, target);
            self.add(BoundTool { previous_name: spec.previous_name, ..tool })?;
        }

        Ok(())
    }

    async fn add_upstream(
        &mut self,
        server: McpServer,
        source: &Source,
        requirements: &HashMap<String, ToolRequirements>,
    ) -> Result {
        let offered = |permission: &&ToolPermission| {
            permission.server.as_ref() == Some(&server.prefix)
                && server
                    .tools
                    .as_ref()
                    .is_none_or(|tools| tools.iter().any(|tool| *tool == *permission.name))
        };
        let permissions: Vec<_> = source.permissions.iter().filter(offered).collect();
        let discovered = discover(&server, &permissions).await;
        let server = Arc::new(server);

        for definition in discovered {
            let Some(permission) = source.permission(&definition.name) else {
                continue;
            };

            let mut permission = permission.clone();
            permission.constraints.extend(server.constraints.iter().cloned());
            let target = Target::Upstream(server.clone());
            self.add(source.bind(definition, permission, requirements, target))?;
        }

        Ok(())
    }

    fn add(&mut self, tool: BoundTool) -> Result {
        let name = &tool.definition.name;

        if self.find(name).is_some() {
            let reason = format!("bot {:?} has duplicate tool {name:?}", self.context.bot.name);
            return Err(McpToolError::Definition { reason }.into());
        }

        self.tools.push(tool);
        Ok(())
    }
}

struct Source {
    plugin: Option<String>,
    binding: Option<BotConnectionVersion>,
    permissions: Vec<ToolPermission>,
}

impl Source {
    fn permission(&self, name: &str) -> Option<&ToolPermission> {
        self.permissions.iter().find(|permission| *permission.name == *name)
    }

    fn bind(
        &self,
        mut definition: McpDefinition,
        permission: ToolPermission,
        requirements: &HashMap<String, ToolRequirements>,
        target: Target,
    ) -> BoundTool {
        let requirements = requirements.get(&definition.name).cloned().unwrap_or_default();

        if let Some(input) = &requirements.input {
            definition.input_schema = (input.schema)();
        }

        BoundTool {
            plugin: self.plugin.clone(),
            binding: self.binding.clone(),
            permission,
            requirements,
            definition,
            previous_name: None,
            target,
        }
    }
}

impl BoundTool {
    fn answers_to(&self, name: &str) -> bool {
        self.definition.name == name || self.previous_name == Some(name)
    }

    pub fn used_in<'a>(&'a self, context: &'a ToolContext) -> ToolUse<'a> {
        self.used_as(context, &self.permission, &self.requirements)
    }

    pub fn used_as<'a>(
        &'a self,
        context: &'a ToolContext,
        permission: &'a ToolPermission,
        requirements: &'a ToolRequirements,
    ) -> ToolUse<'a> {
        ToolUse {
            bot_id: context.bot.id,
            plugin: self.plugin.as_deref(),
            binding: self.binding.as_ref(),
            permission,
            requirements,
            origin: context.origin.as_ref(),
        }
    }

    pub async fn further_checks(
        &self,
        context: &ToolContext,
        arguments: JsonObject,
    ) -> Result<Vec<FurtherCheck>> {
        match &self.target {
            Target::Local(toolset) => {
                toolset.further_checks(context, &self.definition.name, arguments.into()).await
            }
            Target::Upstream(_) => Ok(Vec::new()),
        }
    }

    pub async fn resolve(
        &self,
        context: &ToolContext,
        arguments: JsonObject,
    ) -> Result<Option<ResolvedCall>> {
        match &self.target {
            Target::Local(toolset) => toolset.resolve(context, &self.definition.name, arguments.into()).await,
            Target::Upstream(_) => Ok(None),
        }
    }

    pub async fn run(
        &self,
        context: &ToolContext,
        arguments: JsonObject,
        operation_id: Option<Uuid>,
    ) -> Result<ToolAnswer> {
        let name = self.definition.name.as_str();
        let source = context.origin_plugin.as_deref().unwrap_or(API);
        let labels = [
            KeyValue::new("tanuki.bot.id", context.bot.id.to_string()),
            KeyValue::new("tanuki.bot.name", context.bot.name.clone()),
            KeyValue::new("tanuki.plugin", source.to_owned()),
            KeyValue::new("gen_ai.tool.name", name.to_owned()),
        ];
        let span = info_span!(
            "tanuki.tool.run",
            tanuki.bot.id = %context.bot.id,
            tanuki.bot.name = context.bot.name,
            tanuki.plugin = source,
            gen_ai.tool.name = name,
            otel.status_code = Empty,
        );

        CALLS.add(1, &labels);
        let answered = self.answer(context, arguments, operation_id).instrument(span.clone()).await;

        if answered.is_err() {
            span.record("otel.status_code", "ERROR");
        }

        answered
    }

    async fn answer(
        &self,
        context: &ToolContext,
        arguments: JsonObject,
        operation_id: Option<Uuid>,
    ) -> Result<ToolAnswer> {
        match &self.target {
            Target::Local(toolset) => {
                let context = ToolContext { operation_id, ..context.clone() };
                let output = toolset.call(&context, &self.definition.name, arguments.into()).await?;
                Ok(ToolAnswer::Local(output))
            }
            Target::Upstream(server) => {
                Ok(ToolAnswer::Upstream(forward(server, &self.permission, arguments).await?))
            }
        }
    }
}

impl ToolLimit {
    fn allows(&self, plugin: Option<&str>, permission: &ToolPermission, decision: Decision) -> bool {
        match self {
            Self::Named { tools, level } => {
                let named = tools.contains(&*permission.name)
                    || permission.group.as_ref().is_some_and(|group| tools.contains(&*group.name));
                decision == Decision::Allow && named && permission.level <= *level
            }
            Self::Task { changes: true } => plugin.is_some() && decision != Decision::Deny,
            Self::Task { changes: false } => {
                plugin.is_some() && permission.read_only && decision == Decision::Allow
            }
            Self::Teammate => decision != Decision::Deny,
        }
    }
}
