use std::collections::{BTreeSet, HashMap};

use tanuki::prelude::*;
use tanuki::services::{Access, Bots, JoinedTeam, Teams};

use crate::queries;
use crate::schema::{TeamSearch, TeamWork};
use crate::service::{find_request, visible_actors};

const ASKED: usize = 1_000;
const ANSWERED: usize = 4_000;
const CUT: &str = " [The rest was cut]";

#[derive(Service)]
pub struct TeamMemoryService {
    db: Db,
    teams: Dep<dyn Teams>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl TeamMemoryService {
    pub async fn teams(&self, context: &ToolContext) -> Result<Vec<JoinedTeam>> {
        let mut joined = self.teams.list_joined(&context.bot).await?;

        if let Some(team_id) = find_request(context).and_then(|request| request.turn.team_id) {
            joined.retain(|team| team.id == team_id);
        }

        Ok(joined)
    }

    pub async fn search(&self, context: &ToolContext, search: TeamSearch) -> Result<Vec<TeamWork>> {
        let teams: HashMap<_, _> =
            self.teams(context).await?.into_iter().map(|team| (team.id, team.name)).collect();
        let bots = self.usable_bots(context).await?;
        let team_ids: Vec<_> = teams.keys().copied().collect();
        let bot_ids: Vec<_> = bots.keys().copied().collect();
        let actors = visible_actors(context);
        let words = search.query.as_deref();
        let found =
            queries::list_team_entries(&self.db, &team_ids, &bot_ids, &actors, words, search.limit).await?;

        Ok(found
            .into_iter()
            .filter_map(|entry| {
                Some(TeamWork {
                    team: teams.get(&entry.team_id)?.clone(),
                    bot: bots.get(&entry.bot_id)?.clone(),
                    asked: shortened(entry.asked, ASKED),
                    answered: shortened(entry.answered, ANSWERED),
                    occurred_at: entry.created_at,
                })
            })
            .collect())
    }

    async fn usable_bots(&self, context: &ToolContext) -> Result<HashMap<Uuid, String>> {
        let participants: BTreeSet<_> = context.participants.all().into_iter().collect();

        if participants.is_empty() {
            return Ok(HashMap::new());
        }

        let mut bots = self.bots.list().await?;

        for user_id in participants {
            bots = self.access.accessible(bots, user_id).await?;
        }

        Ok(bots.into_iter().map(|bot| (bot.id, bot.name)).collect())
    }
}

fn shortened(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
        text.push_str(CUT);
    }

    text
}
