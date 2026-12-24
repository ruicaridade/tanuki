use tanuki::prelude::*;

use crate::services::team::{TeamCreate, TeamDetail, TeamPatch, TeamService};

#[schema]
pub struct TeamBuilderUpdate {
    #[schemars(description = "The name of the team to change")]
    pub team: String,
    #[garde(dive)]
    pub changes: TeamPatch,
}

#[schema]
pub struct TeamBuilderDelete {
    #[schemars(description = "The name of the team to delete")]
    pub team: String,
}

#[schema]
pub struct DeletedTeam {
    pub deleted: String,
}

#[derive(Service)]
pub struct TeamBuilderTool {
    teams: Dep<TeamService>,
}

#[tools(grant = BotBuilder, external_write = false)]
impl TeamBuilderTool {
    #[tool(
        "List the teams the person you're talking to can see, with each one's purpose, leader and members. \
        hidden_members counts the members they have no access to."
    )]
    async fn list_teams(&self, context: &ToolContext) -> Result<Vec<TeamDetail>> {
        self.teams.list(&context.into()).await
    }

    #[tool(
        "Create a team of bots that its leader can hand work to. The person needs edit access to the \
        leader and access to every member. A person confirms each call in Tanuki before it happens.",
        confirm
    )]
    async fn create_team(&self, context: &ToolContext, draft: TeamCreate) -> Result<TeamDetail> {
        self.teams.create(draft, &context.into()).await
    }

    #[tool(
        "Change a team, named in 'team'. Omit whatever stays the same. The person needs edit access to the \
        leader and access to every bot they add. Someone who can edit a member can also take it off the \
        team. A person confirms each call in Tanuki before it happens.",
        confirm
    )]
    async fn update_team(&self, context: &ToolContext, update: TeamBuilderUpdate) -> Result<TeamDetail> {
        self.teams.update(&update.team, update.changes, &context.into()).await
    }

    #[tool(
        "Delete a team. Its bots stay. The person needs edit access to the leader. A person confirms each \
        call in Tanuki before it happens.",
        confirm
    )]
    async fn delete_team(&self, context: &ToolContext, target: TeamBuilderDelete) -> Result<DeletedTeam> {
        self.teams.delete(&target.team, &context.into()).await?;
        Ok(DeletedTeam { deleted: target.team })
    }
}
