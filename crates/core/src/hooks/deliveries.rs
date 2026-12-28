use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::queries::bot as bots;
use tanuki::services::{ConnectionResolver, Deliveries, DeliveryCheck};
use tanuki::tool::Participants;

#[derive(Debug, thiserror::Error, Failure)]
pub enum DeliveryError {
    #[error("{plugin} doesn't offer {tool} right now")]
    #[failure(unwritten, name = "DeliveryToolMissingError")]
    NotOffered { plugin: String, tool: String },
}

pub struct DeliveryHooks;

impl Owner for DeliveryHooks {
    fn name(&self) -> &str {
        "deliveries"
    }
}

#[hooks]
impl DeliveryHooks {
    #[hook(external_write)]
    async fn deliver(
        &self,
        request: On<DeliveryRequested>,
        tanuki: Dep<Context>,
        connections: Dep<dyn ConnectionResolver>,
        deliveries: Dep<dyn Deliveries>,
        scope: Scope,
        context: HookContext,
    ) -> Result {
        let DeliveryRequested { binding, plugin, tool, arguments } = &**request.body();
        let missing = || DeliveryError::NotOffered { plugin: plugin.clone(), tool: tool.clone() };
        let registry = &tanuki.registry;
        let integration = registry.integration(plugin).ok_or_else(missing)?;
        let (_, permission) =
            registry.permission(tool).filter(|(owner, _)| owner == plugin).ok_or_else(missing)?;

        let connection = connections.resolve_assignment(plugin, binding).await?;
        let bot = bots::get_bot_by_id(scope.db(), binding.bot_id).await?;
        let acting = ToolContext {
            session_id: format!("delivery:{}", request.id()),
            actor_id: format!("bot:{}", bot.id),
            memory_actor_id: format!("bot:{}", bot.id),
            bot: Arc::new(bot),
            initiator_user_id: None,
            participants: Participants::new(None),
            origin: None,
            origin_plugin: None,
            connected: Arc::new([plugin.clone()].into()),
            events: context.events.clone(),
            workspace: None,
            operation_id: context.operation_id,
            workflow_id: None,
        };

        let mut turn = integration.connect(&scope, &acting, connection).await?;
        let toolset = turn.tools.iter().find(|tools| tools.specs().iter().any(|spec| spec.name == tool));
        let toolset = toolset.cloned().ok_or_else(missing)?;
        let check = DeliveryCheck {
            bot_id: binding.bot_id,
            plugin: plugin.clone(),
            binding: Some(binding.clone()),
            permission,
            arguments: arguments.clone(),
            requirements: turn.requirements.remove(tool).unwrap_or_default(),
        };
        let arguments = deliveries.require(check).await?;

        toolset.call(&acting, tool, arguments.into()).await?;
        Ok(())
    }
}
