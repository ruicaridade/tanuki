mod bot_builder;
mod connection;
mod message;
mod profile;
mod skill;
mod status;
mod subscription;
mod task;
mod team;
mod team_builder;
mod teammate;
mod turn;

use std::sync::Arc;

use tanuki::Result;
use tanuki::models::Bot;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::permission::{Decision, ToolPermission};
use tanuki::scope::Scope;
use tanuki::services::{Access, Bots};
use tanuki::tool::{ToolContext, ToolSpec, Toolset};

use crate::services::team::TeamService;

pub use bot_builder::BotBuilderTool;
pub use connection::ConnectionTool;
use message::MessageTool;
use profile::ProfileTool;
use skill::SkillTool;
use status::StatusTool;
use subscription::SubscriptionTool;
use task::TaskTool;
use team::TeamTool;
pub use team_builder::TeamBuilderTool;
use teammate::TeammateTool;
pub use turn::{OpenedPlugins, TurnTools};

pub async fn core(scope: &Scope, bot: &Bot) -> Result<Vec<Arc<dyn Toolset>>> {
    let mut toolsets: Vec<Arc<dyn Toolset>> = vec![
        scope.get::<BotBuilderTool>().await?.into_inner(),
        scope.get::<ConnectionTool>().await?.into_inner(),
        scope.get::<ProfileTool>().await?.into_inner(),
        scope.get::<SkillTool>().await?.into_inner(),
        scope.get::<StatusTool>().await?.into_inner(),
        scope.get::<SubscriptionTool>().await?.into_inner(),
        scope.get::<TaskTool>().await?.into_inner(),
        scope.get::<TeamBuilderTool>().await?.into_inner(),
    ];

    let teams = scope.get::<TeamService>().await?;

    if teams.has_leader(bot).await? {
        toolsets.push(scope.get::<TeamTool>().await?.into_inner());
    }

    if teams.has_member(bot).await? {
        toolsets.push(scope.get::<TeammateTool>().await?.into_inner());
    }

    Ok(toolsets)
}

pub async fn permissions(scope: &Scope, bot: &Bot) -> Result<Vec<ToolPermission>> {
    let mut toolsets = core(scope, bot).await?;
    toolsets.push(scope.get::<MessageTool>().await?.into_inner());

    Ok(toolsets.iter().flat_map(|tools| tools.specs()).map(permission).collect())
}

pub fn permission(spec: &ToolSpec) -> ToolPermission {
    spec.permission().default(if spec.opt_in { Decision::Deny } else { Decision::Allow })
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
