use std::collections::BTreeSet;

use serde_json::{Value, json};
use tanuki_plugin::protocol::PluginBot;
use uuid::Uuid;

use crate::client::{Answer, LinearAccess, LinearApp, LinearClient};
use crate::errors::LinearError;
use crate::labels;
use crate::schema::{
    Assignment, CommentCreate, CommentDetail, IssueCreate, IssueDetail, IssuePatch, Priority,
};
use crate::wire::{
    Author, Comment, FoundIssue, Issue, IssueFields, Labels, NewComment, NewIssue, SavedComment, SavedIssue,
    States, Team, Teams, Users,
};

const TEAM: &str = include_str!("../graphql/team.graphql");
const ISSUE: &str = include_str!("../graphql/issue.graphql");
const STATES: &str = include_str!("../graphql/states.graphql");
const USERS: &str = include_str!("../graphql/users.graphql");
const LABELS: &str = include_str!("../graphql/labels.graphql");
const CREATE_ISSUE: &str = include_str!("../graphql/create_issue.graphql");
const UPDATE_ISSUE: &str = include_str!("../graphql/update_issue.graphql");
const CREATE_COMMENT: &str = include_str!("../graphql/create_comment.graphql");

pub struct LinearIssues<'a> {
    assignment: Assignment,
    access: LinearAccess<'a>,
    author: Author,
}

impl<'a> LinearIssues<'a> {
    pub fn new(client: &'a LinearClient, assignment: Assignment, bot: &PluginBot) -> Self {
        Self {
            access: LinearAccess::new(client, LinearApp::of(&assignment)),
            author: Author {
                create_as_user: bot.display_name.clone(),
                display_icon_url: bot.avatar_url.clone(),
            },
            assignment,
        }
    }

    pub async fn create(&self, draft: IssueCreate, operation_id: Option<Uuid>) -> Answer<IssueDetail> {
        self.require_team(&draft.team)?;
        let team = self.team(&draft.team.to_uppercase()).await?;
        let assignee = match &draft.assignee_email {
            Some(email) => Some(self.user(email).await?),
            None => None,
        };
        let labels = Some(draft.labels).filter(|labels| !labels.is_empty());
        let fields = IssueFields {
            title: Some(draft.title),
            description: draft.description,
            priority: draft.priority.map(priority),
            assignee_id: assignee.map(Some),
            state_id: self.state(&team, draft.state).await?,
            label_ids: self.labels(&team, labels).await?,
        };
        let input = NewIssue { id: operation_id, team_id: &team.id, fields, author: &self.author };

        self.save(CREATE_ISSUE, json!({ "input": input })).await
    }

    pub async fn update(&self, changes: IssuePatch) -> Answer<IssueDetail> {
        let issue = self.find(&changes.issue).await?;

        if changes.changed().is_empty() {
            return Ok(issue.into());
        }

        let assignee = match &changes.assignee_email {
            Some(Some(email)) => Some(Some(self.user(email).await?)),
            Some(None) => Some(None),
            None => None,
        };
        let fields = IssueFields {
            title: changes.title,
            description: changes.description,
            priority: changes.priority.map(priority),
            assignee_id: assignee,
            state_id: self.state(&issue.team, changes.state).await?,
            label_ids: self.labels(&issue.team, changes.labels).await?,
        };

        self.save(UPDATE_ISSUE, json!({ "id": issue.id, "input": fields })).await
    }

    pub async fn comment(&self, draft: CommentCreate, operation_id: Option<Uuid>) -> Answer<CommentDetail> {
        let issue = self.find(&draft.issue).await?;
        let input =
            NewComment { id: operation_id, issue_id: &issue.id, body: draft.body, author: &self.author };
        let answer: SavedComment = self.access.execute(CREATE_COMMENT, json!({ "input": input })).await?;
        let created = answer.saved.comment.filter(|_| answer.saved.success);
        let Comment { id, url } =
            created.ok_or_else(|| LinearError::api("Linear didn't create the comment"))?;

        Ok(CommentDetail { id, url, issue: issue.identifier })
    }

    async fn save(&self, document: &str, variables: Value) -> Answer<IssueDetail> {
        let answer: SavedIssue = self.access.execute(document, variables).await?;
        let saved = answer.saved.issue.filter(|_| answer.saved.success);
        Ok(saved.ok_or_else(|| LinearError::api("Linear didn't save the issue"))?.into())
    }

    async fn find(&self, reference: &str) -> Answer<Issue> {
        let FoundIssue { issue } = self.access.execute(ISSUE, json!({ "id": reference })).await?;
        self.require_team(&issue.team.key)?;
        Ok(issue)
    }

    fn require_team(&self, key: &str) -> Answer<()> {
        if self.assignment.allows(key) {
            return Ok(());
        }

        let allowed = self.assignment.bot_settings.teams.clone().unwrap_or_default();
        Err(LinearError::OtherTeam { team: key.to_owned(), allowed })
    }

    async fn team(&self, key: &str) -> Answer<Team> {
        let Teams { teams } = self.access.execute(TEAM, json!({ "key": key })).await?;
        teams.nodes.into_iter().next().ok_or_else(|| LinearError::not_found("team", key))
    }

    async fn user(&self, email: &str) -> Answer<String> {
        let Users { users } = self.access.execute(USERS, json!({ "email": email.trim() })).await?;
        let user = users.nodes.into_iter().next();
        Ok(user.ok_or_else(|| LinearError::not_found("user with email", email))?.id)
    }

    async fn state(&self, team: &Team, name: Option<String>) -> Answer<Option<String>> {
        let Some(name) = name else {
            return Ok(None);
        };

        let variables = json!({ "team": team.id, "name": name.trim() });
        let States { states } = self.access.execute(STATES, variables).await?;
        let state = states.nodes.into_iter().next();
        let missing = || LinearError::not_found(format!("workflow state in team {}", team.key), name);
        Ok(Some(state.ok_or_else(missing)?.id))
    }

    async fn labels(&self, team: &Team, names: Option<Vec<String>>) -> Answer<Option<Vec<String>>> {
        let Some(names) = names else {
            return Ok(None);
        };

        if names.is_empty() {
            return Ok(Some(Vec::new()));
        }

        let wanted: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        let plain = wanted.iter().filter_map(|name| Some(name.rsplit_once('/')?.1));
        let searched: BTreeSet<&str> = wanted.iter().copied().chain(plain).collect();
        let variables = json!({ "names": searched, "teams": team.lineage() });
        let Labels { labels } = self.access.execute(LABELS, variables).await?;

        wanted.iter().map(|name| labels::closest(team, &labels.nodes, name)).collect::<Answer<_>>().map(Some)
    }
}

fn priority(priority: Priority) -> u8 {
    match priority {
        Priority::None => 0,
        Priority::Urgent => 1,
        Priority::High => 2,
        Priority::Medium => 3,
        Priority::Low => 4,
    }
}
