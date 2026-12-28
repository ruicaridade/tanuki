use tokio::sync::OnceCell;

use crate::client::{Answer, SentryClient};
use crate::connection::SentryBotSettings;
use crate::details::event_detail;
use crate::errors::SentryError;
use crate::schema::{
    EventDetail, EventListItem, EventRead, IssueDetail, IssueEvents, IssueId, IssueListItem, IssueRead,
    IssueSearch, IssueStatus, NoteDetail, ProjectListItem,
};
use crate::wire::{Actor, Issue, IssueUpdate, Project};

pub struct SentryIssues {
    client: SentryClient,
    settings: SentryBotSettings,
    projects: OnceCell<Vec<Project>>,
}

impl SentryIssues {
    pub fn new(client: SentryClient, settings: SentryBotSettings) -> Self {
        Self { client, settings, projects: OnceCell::new() }
    }

    pub async fn list_projects(&self) -> Answer<Vec<ProjectListItem>> {
        Ok(self.visible_projects().await?.cloned().map(ProjectListItem::from).collect())
    }

    pub async fn search(&self, search: &IssueSearch) -> Answer<Vec<IssueListItem>> {
        let wanted = |project: &str| search.project.as_ref().is_none_or(|only| **only == *project);
        let mut project_ids = Vec::new();

        if let Some(project) = search.project.as_ref().filter(|project| !self.settings.allows(project)) {
            return Err(SentryError::ProjectNotAllowed { project: project.to_string() });
        }

        if search.project.is_some() || !self.settings.projects.is_empty() {
            let visible = self.visible_projects().await?;
            project_ids
                .extend(visible.filter(|project| wanted(&project.slug)).map(|project| project.id.clone()));

            if project_ids.is_empty() {
                return Ok(Vec::new());
            }
        }

        let mut issues = self.client.list_issues(search, &project_ids).await?;
        issues.retain(|issue| wanted(&issue.project.slug) && self.settings.allows(&issue.project.slug));
        Ok(issues.into_iter().map(IssueListItem::from).collect())
    }

    pub async fn read(&self, read: &IssueRead) -> Answer<IssueDetail> {
        let issue = self.find(&read.issue).await?;
        let event = match self.client.get_issue_event(&issue.id, read.event).await {
            Ok(event) => Some(event_detail(event, &issue.project.slug)),
            Err(error) if error.is_missing() => None,
            Err(error) => return Err(error),
        };

        Ok(IssueDetail { issue: issue.into(), event })
    }

    pub async fn list_events(&self, request: &IssueEvents) -> Answer<Vec<EventListItem>> {
        let issue = self.find(&request.issue).await?;
        let events = self.client.list_issue_events(&issue.id, request).await?;
        Ok(events.into_iter().map(EventListItem::from).collect())
    }

    pub async fn read_event(&self, read: &EventRead) -> Answer<EventDetail> {
        if !self.visible_projects().await?.any(|project| project.slug == *read.project) {
            return Err(SentryError::ProjectNotAllowed { project: read.project.to_string() });
        }

        let event = self.client.get_event(&read.project, &read.event_id.to_lowercase()).await?;
        Ok(event_detail(event, &read.project))
    }

    pub async fn update_status(&self, mut issue: Issue, status: IssueStatus) -> Answer<IssueListItem> {
        issue.status = status.to_string();
        issue.substatus = status.substatus().map(str::to_owned);

        let changes = IssueUpdate {
            status: Some(issue.status.clone()),
            substatus: issue.substatus.clone(),
            ..IssueUpdate::default()
        };
        self.change(issue, changes).await
    }

    pub async fn assign(&self, mut issue: Issue, assignee: Option<String>) -> Answer<IssueListItem> {
        issue.assigned_to = assignee.clone().map(|name| Actor { name: Some(name), ..Actor::default() });

        let changes =
            IssueUpdate { assigned_to: Some(assignee.unwrap_or_default()), ..IssueUpdate::default() };
        self.change(issue, changes).await
    }

    pub async fn add_note(&self, issue: Issue, text: &str) -> Answer<NoteDetail> {
        let created = self.client.create_note(&issue.id, text).await?;
        Ok(NoteDetail { id: created.id, issue: issue.into() })
    }

    async fn change(&self, expected: Issue, changes: IssueUpdate) -> Answer<IssueListItem> {
        self.client.update_issue(&expected.id, &changes).await?;
        Ok(self.client.get_issue(&expected.id).await.unwrap_or(expected).into())
    }

    pub async fn changeable(&self, reference: &str, tool: &str) -> Answer<Issue> {
        let reference: IssueId = reference.parse().map_err(|_| unavailable(reference))?;
        let issue = self.client.get_issue(&reference).await?;

        if !self.settings.allows(&issue.project.slug) {
            return Err(SentryError::Denied { tool: tool.to_owned() });
        }

        Ok(issue)
    }

    async fn find(&self, issue: &str) -> Answer<Issue> {
        match self.client.get_issue(issue).await {
            Ok(found) if self.settings.allows(&found.project.slug) => Ok(found),
            Ok(_) => Err(unavailable(issue)),
            Err(error) if error.is_missing() => Err(unavailable(issue)),
            Err(error) => Err(error),
        }
    }

    async fn visible_projects(&self) -> Answer<impl Iterator<Item = &Project>> {
        let projects = self.projects.get_or_try_init(|| self.client.list_projects()).await?;
        Ok(projects.iter().filter(|project| self.settings.allows(&project.slug)))
    }
}

fn unavailable(issue: &str) -> SentryError {
    SentryError::IssueUnavailable { issue: issue.to_owned() }
}
