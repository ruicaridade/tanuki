use std::collections::{BTreeSet, HashMap};

use serde_json::json;
use tanuki::prelude::*;
use tanuki::schema::bot::BotName;
use tanuki::services::{Access, Bots, JoinedTeam, Teams};
use tanuki::text;

use crate::prompts::PROMPTS;
use crate::queries::team::{self as queries, Team, TeamMember};
use crate::queries::{bot as bots, control as controls};
use crate::services::bot::{BotError, require_custom};

const LED_TEAMS: usize = 20;
const MEMBERS: usize = 50;
const OPENED: &str = "Hand them work with delegate_tasks, naming this team. They don't see this \
    conversation, so put everything they need in the task.";

text!(pub TeamName(1..=50, trim) matching r"^[^\r\n/]+$");
text!(pub TeamPurpose(1..=500, trim));
text!(pub TeamRole(1..=300, trim));

#[derive(Debug, thiserror::Error, Failure)]
pub enum TeamError {
    #[error("There is no team '{name}' that you can use here")]
    #[failure(status = NOT_FOUND, name = "TeamNotFoundError")]
    NotFound { name: String },
    #[error("A team named '{name}' already exists")]
    #[failure(status = CONFLICT, name = "TeamExistsError")]
    Exists { name: String },
    #[error("'{name}' can't join teams. Someone who can edit it can turn that on in its profile")]
    #[failure(status = CONFLICT, name = "BotCannotJoinTeamsError")]
    CannotJoin { name: String },
    #[error("'{name}' has to be a member of the team, because it leads it")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TeamLeaderMissingError")]
    LeaderMissing { name: String },
    #[error("'{name}' isn't on the team {team}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "NotTeamMemberError")]
    NotMember { name: String, team: String },
    #[error("A team can have at most {MEMBERS} members")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TeamTooLargeError")]
    TooLarge,
    #[error("A bot can lead at most {LED_TEAMS} teams")]
    #[failure(status = CONFLICT, name = "TooManyTeamsError")]
    TooMany,
}

#[schema]
pub struct TeamMemberUpdate {
    #[schemars(description = "The bot's handle")]
    pub bot: BotName,
    #[schemars(description = "What the bot does on this team")]
    pub role: TeamRole,
}

#[schema]
pub struct TeamCreate {
    pub name: TeamName,
    #[schemars(description = "What kind of work the team is for; its leader reads this to pick a team")]
    pub purpose: TeamPurpose,
    #[schemars(description = "The handle of the bot that hands out the work. It must be a member too")]
    pub leader: BotName,
    #[garde(length(min = 1, max = MEMBERS), dive)]
    pub members: Vec<TeamMemberUpdate>,
}

#[schema]
#[derive(Default)]
pub struct TeamPatch {
    #[serde(default)]
    pub name: Option<TeamName>,
    #[serde(default)]
    #[schemars(description = "What kind of work the team is for; its leader reads this to pick a team")]
    pub purpose: Option<TeamPurpose>,
    #[serde(default)]
    #[schemars(description = "The handle of the member that hands out the work")]
    pub leader: Option<BotName>,
    #[serde(default)]
    #[garde(length(max = MEMBERS), dive)]
    #[schemars(description = "Members to add, or to give another role. Everyone else stays as they are")]
    pub members: Vec<TeamMemberUpdate>,
    #[serde(default)]
    #[garde(length(max = MEMBERS))]
    #[schemars(description = "The handles of the members to take off the team")]
    pub remove: Vec<BotName>,
}

#[schema]
pub struct TeamMemberDetail {
    pub bot: String,
    pub display_name: String,
    pub description: String,
    pub role: String,
    pub removable: bool,
}

#[schema]
pub struct TeamDetail {
    pub name: String,
    pub purpose: String,
    pub leader: Option<String>,
    pub members: Vec<TeamMemberDetail>,
    pub hidden_members: usize,
    pub editable: bool,
}

#[schema]
pub struct Teammate {
    pub bot: String,
    pub display_name: String,
    pub description: String,
    pub role: String,
}

#[schema]
pub struct OpenedTeam {
    pub team: String,
    pub purpose: String,
    pub members: Vec<Teammate>,
    pub next: String,
}

pub struct TeamEditor {
    pub user_id: Option<Uuid>,
    pub participants: Vec<Option<Uuid>>,
}

pub struct ReachableTeam {
    pub id: Uuid,
    pub name: String,
    pub purpose: String,
    pub teammates: Vec<(Bot, String)>,
}

impl ReachableTeam {
    pub fn require(&self, name: &str) -> Result<&Bot, TeamError> {
        let found = self.teammates.iter().find(|(teammate, _)| teammate.name == name);
        let missing = || TeamError::NotMember { name: name.to_owned(), team: self.name.clone() };
        found.map(|(teammate, _)| teammate).ok_or_else(missing)
    }
}

#[derive(Service)]
#[service(dyn Teams)]
pub struct TeamService {
    events: EventSink,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl From<&User> for TeamEditor {
    fn from(user: &User) -> Self {
        Self { user_id: Some(user.id), participants: vec![Some(user.id)] }
    }
}

impl From<&ToolContext> for TeamEditor {
    fn from(context: &ToolContext) -> Self {
        Self { user_id: context.initiator_user_id, participants: context.participants.all() }
    }
}

#[async_trait]
impl Teams for TeamService {
    async fn list_joined(&self, bot: &Bot) -> Result<Vec<JoinedTeam>> {
        let teams = queries::list_joined_teams(self.events.db(), bot.id).await?;
        let joined = teams.into_iter().map(|team| JoinedTeam {
            id: team.id,
            leads: team.leader_id == bot.id,
            name: team.name,
        });
        Ok(joined.collect())
    }
}

impl TeamService {
    pub async fn list(&self, editor: &TeamEditor) -> Result<Vec<TeamDetail>> {
        let mut teams = queries::list_teams(self.events.db()).await?;
        let members = self.members_of(&teams).await?;
        let levels = self.levels(&editor.participants).await?;
        teams.retain(|team| is_visible(team, members.get(&team.id).map_or(&[], Vec::as_slice), &levels));
        self.describe(teams, editor).await
    }

    pub async fn create(&self, draft: TeamCreate, editor: &TeamEditor) -> Result<TeamDetail> {
        let db = self.events.db();
        self.require_free_name(&draft.name).await?;

        let leader = self.require_leader(&draft.leader, editor).await?;
        let mut team = Team {
            id: Uuid::now_v7(),
            name: draft.name.into_inner(),
            purpose: draft.purpose.into_inner(),
            leader_id: leader.id,
        };

        queries::create_team(db, &team).await?;
        self.add_members(&team, &draft.members, editor).await?;

        let member_ids = self.settle(&team, &leader.name).await?;
        let created = TeamCreated {
            bot_id: team.leader_id,
            team_id: team.id,
            name: std::mem::take(&mut team.name),
            member_ids,
            user_id: editor.user_id,
        };
        self.events.emit(created).await?;

        self.get(team.id, editor).await
    }

    pub async fn update(&self, name: &str, changes: TeamPatch, editor: &TeamEditor) -> Result<TeamDetail> {
        let db = self.events.db();
        let mut team = self.get_visible(name, editor).await?;
        let mut leader = self.leader_of(&team).await?;
        let only_removes = changes.name.is_none()
            && changes.purpose.is_none()
            && changes.leader.is_none()
            && changes.members.is_empty();

        if !only_removes {
            self.require_level(&leader, editor, BotAccessLevel::Edit).await?;
        }

        if let Some(name) = changes.name.map(TeamName::into_inner) {
            if name.to_lowercase() != team.name.to_lowercase() {
                self.require_free_name(&name).await?;
            }

            team.name = name;
        }

        if let Some(purpose) = changes.purpose {
            team.purpose = purpose.into_inner();
        }

        if let Some(name) = changes.leader.filter(|name| **name != leader.name) {
            leader = self.require_leader(&name, editor).await?;
            team.leader_id = leader.id;
        }

        self.add_members(&team, &changes.members, editor).await?;
        self.remove_members(&team, &changes.remove, editor).await?;
        queries::update_team(db, &team).await?;

        let member_ids = self.settle(&team, &leader.name).await?;
        let updated = TeamUpdated {
            bot_id: team.leader_id,
            team_id: team.id,
            name: team.name.clone(),
            member_ids,
            user_id: editor.user_id,
        };
        self.events.emit(updated).await?;

        self.get(team.id, editor).await
    }

    pub async fn delete(&self, name: &str, editor: &TeamEditor) -> Result {
        let team = self.get_visible(name, editor).await?;
        let leader = self.leader_of(&team).await?;
        self.require_level(&leader, editor, BotAccessLevel::Edit).await?;

        queries::delete_team(self.events.db(), team.id).await?;
        let deleted = TeamDeleted {
            bot_id: team.leader_id,
            team_id: team.id,
            name: team.name,
            user_id: editor.user_id,
        };
        self.events.emit(deleted).await?;
        Ok(())
    }

    pub async fn has_leader(&self, bot: &Bot) -> Result<bool> {
        queries::exists_led_team(self.events.db(), bot.id).await
    }

    pub async fn has_member(&self, bot: &Bot) -> Result<bool> {
        queries::exists_member(self.events.db(), bot.id).await
    }

    pub async fn list_reachable(
        &self,
        bot: &Bot,
        participants: &[Option<Uuid>],
    ) -> Result<Vec<ReachableTeam>> {
        let teams = queries::list_led_teams(self.events.db(), bot.id).await?;
        self.reach(teams, bot, participants).await
    }

    pub async fn find_shared(
        &self,
        bot: &Bot,
        participants: &[Option<Uuid>],
        team_id: Uuid,
    ) -> Result<Option<ReachableTeam>> {
        let db = self.events.db();

        if queries::find_role(db, team_id, bot.id).await?.is_none() {
            return Ok(None);
        }

        let team = queries::find_team(db, team_id).await?;
        Ok(self.reach(team.into_iter().collect(), bot, participants).await?.into_iter().next())
    }

    async fn reach(
        &self,
        teams: Vec<Team>,
        bot: &Bot,
        participants: &[Option<Uuid>],
    ) -> Result<Vec<ReachableTeam>> {
        if teams.is_empty() {
            return Ok(Vec::new());
        }

        let levels = self.levels(participants).await?;
        let mut members = self.members_of(&teams).await?;
        let known: HashMap<_, _> = self.bots.list().await?.into_iter().map(|bot| (bot.id, bot)).collect();
        let reachable = teams.into_iter().filter_map(|team| {
            let teammates: Vec<_> = members
                .remove(&team.id)
                .unwrap_or_default()
                .into_iter()
                .filter(|member| member.bot_id != bot.id && levels.contains_key(&member.bot_id))
                .filter_map(|member| Some((known.get(&member.bot_id)?.clone(), member.role)))
                .collect();

            (!teammates.is_empty()).then_some(ReachableTeam {
                id: team.id,
                name: team.name,
                purpose: team.purpose,
                teammates,
            })
        });
        Ok(reachable.collect())
    }

    pub async fn get_reachable(
        &self,
        bot: &Bot,
        participants: &[Option<Uuid>],
        name: &str,
    ) -> Result<ReachableTeam> {
        let teams = self.list_reachable(bot, participants).await?;
        let wanted = name.trim().to_lowercase();
        let found = teams.into_iter().find(|team| team.name.to_lowercase() == wanted);
        Ok(found.ok_or_else(|| TeamError::NotFound { name: name.to_owned() })?)
    }

    pub async fn open(&self, context: &ToolContext, name: &str) -> Result<OpenedTeam> {
        let team = self.get_reachable(&context.bot, &context.participants.all(), name).await?;
        let member = |(bot, role): (Bot, String)| Teammate {
            bot: bot.name,
            display_name: bot.display_name,
            description: bot.description,
            role,
        };

        Ok(OpenedTeam {
            team: team.name,
            purpose: team.purpose,
            members: team.teammates.into_iter().map(member).collect(),
            next: OPENED.to_owned(),
        })
    }

    pub async fn introduce(&self, context: &ToolContext) -> Result<Option<String>> {
        let teams = self.list_reachable(&context.bot, &context.participants.all()).await?;

        if teams.is_empty() {
            return Ok(None);
        }

        let described: Vec<_> =
            teams.iter().map(|team| json!({ "name": team.name, "purpose": team.purpose })).collect();
        PROMPTS.render("teams.md.j2", json!({ "teams": described })).map(Some)
    }

    async fn get(&self, team_id: Uuid, editor: &TeamEditor) -> Result<TeamDetail> {
        let team = queries::find_team(self.events.db(), team_id).await?;
        let described = self.describe(team.into_iter().collect(), editor).await?;
        Ok(described.into_iter().next().ok_or_else(|| TeamError::NotFound { name: team_id.to_string() })?)
    }

    async fn describe(&self, teams: Vec<Team>, editor: &TeamEditor) -> Result<Vec<TeamDetail>> {
        let levels = self.levels(&editor.participants).await?;
        let mut members = self.members_of(&teams).await?;
        let known: HashMap<_, _> = self.bots.list().await?.into_iter().map(|bot| (bot.id, bot)).collect();
        let edits = |bot_id: Uuid| levels.get(&bot_id) >= Some(&BotAccessLevel::Edit);
        let mut described = Vec::new();

        for team in teams {
            let members = members.remove(&team.id).unwrap_or_default();
            let editable = edits(team.leader_id);
            let shown: Vec<_> = members
                .iter()
                .filter(|member| levels.contains_key(&member.bot_id))
                .filter_map(|member| {
                    let bot = known.get(&member.bot_id)?;

                    Some(TeamMemberDetail {
                        bot: bot.name.clone(),
                        display_name: bot.display_name.clone(),
                        description: bot.description.clone(),
                        role: member.role.clone(),
                        removable: bot.id != team.leader_id && (editable || edits(bot.id)),
                    })
                })
                .collect();
            let leader = known.get(&team.leader_id).filter(|leader| levels.contains_key(&leader.id));

            described.push(TeamDetail {
                name: team.name,
                purpose: team.purpose,
                leader: leader.map(|leader| leader.name.clone()),
                hidden_members: members.len() - shown.len(),
                members: shown,
                editable,
            });
        }

        Ok(described)
    }

    async fn get_visible(&self, name: &str, editor: &TeamEditor) -> Result<Team> {
        let not_found = || TeamError::NotFound { name: name.to_owned() };
        let team =
            queries::find_team_for_update(self.events.db(), name.trim()).await?.ok_or_else(not_found)?;
        let members = queries::list_members(self.events.db(), &[team.id]).await?;

        if !is_visible(&team, &members, &self.levels(&editor.participants).await?) {
            return Err(not_found().into());
        }

        Ok(team)
    }

    pub async fn find_visible(&self, name: &str, user: &TeamEditor) -> Result<Team> {
        let db = self.events.db();
        let not_found = || TeamError::NotFound { name: name.to_owned() };
        let team = queries::find_team_by_name(db, name.trim()).await?.ok_or_else(not_found)?;
        let members = queries::list_members(db, &[team.id]).await?;

        if !is_visible(&team, &members, &self.levels(&user.participants).await?) {
            return Err(not_found().into());
        }

        Ok(team)
    }

    async fn leader_of(&self, team: &Team) -> Result<Bot> {
        let found = self.bots.find(team.leader_id).await?;
        Ok(found.ok_or_else(|| TeamError::NotFound { name: team.name.clone() })?)
    }

    async fn require_leader(&self, name: &str, editor: &TeamEditor) -> Result<Bot> {
        let leader = self.bots.get(name).await?;
        self.require_level(&leader, editor, BotAccessLevel::Edit).await?;
        require_custom(&leader)?;

        controls::create_control(self.events.db(), leader.id).await?;
        controls::get_control_for_update(self.events.db(), leader.id).await?;

        if queries::list_led_teams(self.events.db(), leader.id).await?.len() >= LED_TEAMS {
            return Err(TeamError::TooMany.into());
        }

        Ok(leader)
    }

    async fn require_level(&self, bot: &Bot, editor: &TeamEditor, level: BotAccessLevel) -> Result {
        if editor.participants.is_empty() {
            return Err(BotError::NotFound { name: bot.name.clone() }.into());
        }

        for user_id in &editor.participants {
            self.access.require(bot, *user_id, level).await?;
        }

        Ok(())
    }

    async fn require_free_name(&self, name: &str) -> Result {
        if queries::exists_team(self.events.db(), name).await? {
            return Err(TeamError::Exists { name: name.to_owned() }.into());
        }

        Ok(())
    }

    async fn add_members(&self, team: &Team, members: &[TeamMemberUpdate], editor: &TeamEditor) -> Result {
        let db = self.events.db();
        let roles: HashMap<_, _> = members.iter().map(|member| (&*member.bot, &*member.role)).collect();
        let mut added = Vec::new();

        for (name, role) in roles {
            let bot = self.bots.get(name).await?;
            self.require_level(&bot, editor, BotAccessLevel::Use).await?;
            require_custom(&bot)?;
            added.push((bot, role.to_owned()));
        }

        let bot_ids: Vec<_> = added.iter().map(|(bot, _)| bot.id).collect();
        let joinable = bots::list_joinable_bots_for_update(db, &bot_ids).await?;

        if let Some((refused, _)) = added.iter().find(|(bot, _)| !joinable.contains(&bot.id)) {
            return Err(TeamError::CannotJoin { name: refused.name.clone() }.into());
        }

        let roles: Vec<_> = added.into_iter().map(|(_, role)| role).collect();
        queries::update_members(db, team.id, &bot_ids, &roles).await
    }

    async fn remove_members(&self, team: &Team, names: &[BotName], editor: &TeamEditor) -> Result {
        if names.is_empty() {
            return Ok(());
        }

        let db = self.events.db();
        let levels = self.levels(&editor.participants).await?;
        let leads = levels.get(&team.leader_id) >= Some(&BotAccessLevel::Edit);
        let mut removed = Vec::new();

        for name in names {
            let bot = self.bots.get(name).await?;
            let level = if leads { BotAccessLevel::Use } else { BotAccessLevel::Edit };
            self.require_level(&bot, editor, level).await?;

            if queries::find_role(db, team.id, bot.id).await?.is_none() {
                return Err(TeamError::NotMember { name: bot.name, team: team.name.clone() }.into());
            }

            removed.push(bot.id);
        }

        queries::delete_members(db, team.id, &removed).await
    }

    async fn settle(&self, team: &Team, leader: &str) -> Result<Vec<Uuid>> {
        let members = queries::list_members(self.events.db(), &[team.id]).await?;

        if members.len() > MEMBERS {
            return Err(TeamError::TooLarge.into());
        }

        if members.iter().all(|member| member.bot_id != team.leader_id) {
            return Err(TeamError::LeaderMissing { name: leader.to_owned() }.into());
        }

        Ok(members.into_iter().map(|member| member.bot_id).collect())
    }

    async fn members_of(&self, teams: &[Team]) -> Result<HashMap<Uuid, Vec<TeamMember>>> {
        let team_ids: Vec<_> = teams.iter().map(|team| team.id).collect();
        let mut members = HashMap::<_, Vec<_>>::new();

        for member in queries::list_members(self.events.db(), &team_ids).await? {
            members.entry(member.team_id).or_default().push(member);
        }

        Ok(members)
    }

    async fn levels(&self, participants: &[Option<Uuid>]) -> Result<HashMap<Uuid, BotAccessLevel>> {
        let bots = self.bots.list().await?;
        let participants: BTreeSet<_> = participants.iter().copied().collect();
        let mut shared: Option<HashMap<Uuid, BotAccessLevel>> = None;

        for user_id in participants {
            let held = self.access.levels(&bots, user_id).await?;
            shared = Some(match shared {
                None => held,
                Some(shared) => shared
                    .into_iter()
                    .filter_map(|(bot_id, level)| Some((bot_id, level.min(*held.get(&bot_id)?))))
                    .collect(),
            });
        }

        Ok(shared.unwrap_or_default())
    }
}

fn is_visible(team: &Team, members: &[TeamMember], levels: &HashMap<Uuid, BotAccessLevel>) -> bool {
    levels.contains_key(&team.leader_id)
        || members.iter().any(|member| levels.get(&member.bot_id) >= Some(&BotAccessLevel::Edit))
}
