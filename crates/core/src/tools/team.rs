use tanuki::prelude::*;

use crate::services::team::{OpenedTeam, TeamService};

#[schema]
pub struct TeamOpen {
    #[schemars(description = "The team's name, as your instructions list it")]
    pub team: String,
}

#[derive(Service)]
pub struct TeamTool {
    teams: Dep<TeamService>,
}

#[tools(external_write = false)]
impl TeamTool {
    #[tool(
        "See who is on a team you lead, what each bot is and what it does on the team. Do this before you \
        hand the team work.",
        read_only,
        scope = Reply
    )]
    async fn open_team(&self, context: &ToolContext, wanted: TeamOpen) -> Result<OpenedTeam> {
        self.teams.open(context, &wanted.team).await
    }
}
