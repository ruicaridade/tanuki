use std::iter::successors;

use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use tanuki::prelude::*;

use crate::schema::{CommentBody, Description, IssueDetail, Title};

#[derive(Deserialize)]
pub struct Nodes<T> {
    pub nodes: Vec<T>,
}

#[derive(Deserialize)]
pub struct Reference {
    pub id: String,
}

#[derive(Clone, Deserialize)]
pub struct TeamParent {
    id: String,
    parent: Option<Box<Self>>,
}

#[derive(Clone, Deserialize)]
pub struct Team {
    pub id: String,
    pub key: String,
    parent: Option<Box<TeamParent>>,
}

impl Team {
    pub fn lineage(&self) -> Vec<&str> {
        let ancestors = successors(self.parent.as_deref(), |team| team.parent.as_deref());
        [self.id.as_str()].into_iter().chain(ancestors.map(|team| team.id.as_str())).collect()
    }
}

#[derive(Clone, Deserialize)]
pub struct Issue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    pub url: String,
    pub team: Team,
}

impl From<Issue> for IssueDetail {
    fn from(issue: Issue) -> Self {
        Self {
            id: issue.id,
            identifier: issue.identifier,
            title: issue.title,
            url: issue.url,
            team: issue.team.key,
        }
    }
}

#[derive(Deserialize)]
pub struct LabelGroup {
    pub name: String,
}

#[derive(Deserialize)]
pub struct Label {
    pub id: String,
    pub name: String,
    pub team: Option<Reference>,
    pub parent: Option<LabelGroup>,
}

impl Label {
    pub fn qualified_name(&self) -> String {
        match &self.parent {
            Some(group) => format!("{}/{}", group.name, self.name),
            None => self.name.clone(),
        }
    }
}

#[derive(Deserialize)]
pub struct Teams {
    pub teams: Nodes<Team>,
}

#[derive(Deserialize)]
pub struct Users {
    pub users: Nodes<Reference>,
}

#[derive(Deserialize)]
pub struct States {
    #[serde(rename = "workflowStates")]
    pub states: Nodes<Reference>,
}

#[derive(Deserialize)]
pub struct Labels {
    #[serde(rename = "issueLabels")]
    pub labels: Nodes<Label>,
}

#[derive(Deserialize)]
pub struct FoundIssue {
    pub issue: Issue,
}

#[derive(Deserialize)]
pub struct SavedIssue {
    #[serde(rename = "issueCreate", alias = "issueUpdate")]
    pub saved: IssueResult,
}

#[derive(Deserialize)]
pub struct IssueResult {
    pub success: bool,
    pub issue: Option<Issue>,
}

#[derive(Deserialize)]
pub struct Comment {
    pub id: String,
    pub url: String,
}

#[derive(Deserialize)]
pub struct SavedComment {
    #[serde(rename = "commentCreate")]
    pub saved: CommentResult,
}

#[derive(Deserialize)]
pub struct CommentResult {
    pub success: bool,
    pub comment: Option<Comment>,
}

#[skip_serializing_none]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub create_as_user: String,
    pub display_icon_url: Option<String>,
}

#[skip_serializing_none]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueFields {
    pub title: Option<Title>,
    pub description: Option<Description>,
    pub priority: Option<u8>,
    pub assignee_id: Option<Option<String>>,
    pub state_id: Option<String>,
    pub label_ids: Option<Vec<String>>,
}

#[skip_serializing_none]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewIssue<'a> {
    pub id: Option<Uuid>,
    pub team_id: &'a str,
    #[serde(flatten)]
    pub fields: IssueFields,
    #[serde(flatten)]
    pub author: &'a Author,
}

#[skip_serializing_none]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewComment<'a> {
    pub id: Option<Uuid>,
    pub issue_id: &'a str,
    pub body: CommentBody,
    #[serde(flatten)]
    pub author: &'a Author,
}
