mod bot_builder;
mod connection;
mod profile;
mod skill;
mod subscription;
mod task;
mod turn;

use std::sync::Arc;

use tanuki::Result;
use tanuki::models::Bot;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::permission::{Decision, ToolPermission};
use tanuki::scope::Scope;
use tanuki::services::{Access, Bots};
use tanuki::tool::{ToolContext, Toolset};

use crate::builtins::grants;

pub use bot_builder::BotBuilderTool;
pub use connection::ConnectionTool;
use profile::ProfileTool;
use skill::SkillTool;
use subscription::SubscriptionTool;
use task::TaskTool;
pub use turn::{OpenedPlugins, TurnTools};

pub async fn core(scope: &Scope) -> Result<Vec<Arc<dyn Toolset>>> {
    Ok(vec![
        scope.get::<BotBuilderTool>().await?.into_inner(),
        scope.get::<ConnectionTool>().await?.into_inner(),
        scope.get::<ProfileTool>().await?.into_inner(),
        scope.get::<SkillTool>().await?.into_inner(),
        scope.get::<SubscriptionTool>().await?.into_inner(),
        scope.get::<TaskTool>().await?.into_inner(),
    ])
}

pub async fn permissions(scope: &Scope, bot: &Bot) -> Result<Vec<ToolPermission>> {
    let given = grants(bot);
    let toolsets = core(scope).await?;
    let offered = toolsets.iter().filter(|tools| tools.grant().is_none_or(|grant| given.contains(&grant)));

    Ok(offered
        .flat_map(|tools| tools.specs())
        .map(|spec| spec.permission().default(Decision::Allow))
        .collect())
}

async fn require_bot(
    bots: &dyn Bots,
    access: &dyn Access,
    context: &ToolContext,
    name: &str,
    level: BotAccessLevel,
) -> Result<Bot> {
    let bot = bots.get(name).await?;

    for user_id in context.participants.all() {
        access.require(&bot, user_id, level).await?;
    }

    Ok(bot)
}
