use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use tanuki::prelude::*;
use tanuki::turn::{Lookup, ResourceFact, ResourceRule, ToolRequirements};
use tokio::sync::OnceCell;

use crate::client::{Answer, SentryClient};
use crate::details::event_detail;
use crate::errors::SentryError;
use crate::schema::{
    EventDetail, EventListItem, EventRead, IssueAssign, IssueDetail, IssueEvents, IssueId, IssueListItem,
    IssueRead, IssueSearch, IssueStatusUpdate, NoteCreate, NoteDetail, ProjectListItem, SentryBotSettings,
};
use crate::wire::{Actor, Issue, IssueUpdate, Project};

pub struct SentryIssues {
    client: SentryClient,
    settings: SentryBotSettings,
    projects: OnceCell<Vec<Project>>,
    resolved: Mutex<HashMap<String, Issue>>,
}

impl SentryIssues {
    pub fn new(client: SentryClient, settings: SentryBotSettings) -> Self {
        Self { client, settings, projects: OnceCell::new(), resolved: Mutex::default() }
    }

    pub fn in_allowed_project(self: Arc<Self>) -> ToolRequirements {
        let allowed = self.settings.projects.iter().map(ToString::to_string).collect::<Vec<_>>();
        let lookup: Lookup = Arc::new(move |reference| {
            let issues = self.clone();
            Box::pin(async move { issues.resolve(&reference).await })
        });
        let resource = ResourceRule {
            argument: "issue".to_owned(),
            lookup,
            values: (!allowed.is_empty()).then_some(allowed),
            different_from: None,
        };

        ToolRequirements { resource: Some(resource), ..ToolRequirements::default() }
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

    pub async fn update_status(&self, update: &IssueStatusUpdate) -> Answer<IssueListItem> {
        let mut issue = self.resolved(&update.issue)?;

        issue.status = update.status.to_string();
        issue.substatus = update.status.substatus().map(str::to_owned);

        let changes = IssueUpdate {
            status: Some(issue.status.clone()),
            substatus: issue.substatus.clone(),
            ..IssueUpdate::default()
        };
        self.change(issue, changes).await
    }

    pub async fn assign(&self, assignment: &IssueAssign) -> Answer<IssueListItem> {
        let mut issue = self.resolved(&assignment.issue)?;
        let assignee = assignment.assignee.as_ref().map(ToString::to_string);

        issue.assigned_to = assignee.clone().map(|name| Actor { name: Some(name), ..Actor::default() });

        let changes =
            IssueUpdate { assigned_to: Some(assignee.unwrap_or_default()), ..IssueUpdate::default() };
        self.change(issue, changes).await
    }

    pub async fn add_note(&self, note: &NoteCreate) -> Answer<NoteDetail> {
        let issue = self.resolved(&note.issue)?;
        let created = self.client.create_note(&issue.id, &note.text).await?;
        Ok(NoteDetail { id: created.id, issue: issue.into() })
    }

    async fn change(&self, expected: Issue, changes: IssueUpdate) -> Answer<IssueListItem> {
        self.client.update_issue(&expected.id, &changes).await?;
        Ok(self.client.get_issue(&expected.id).await.unwrap_or(expected).into())
    }

    async fn resolve(&self, reference: &str) -> Result<ResourceFact> {
        let reference: IssueId = reference.parse().map_err(|_| unavailable(reference))?;
        let issue = self.client.get_issue(&reference).await?;
        let fact = ResourceFact {
            identity: issue.id.clone(),
            scope: issue.project.slug.clone(),
            additional_scopes: Vec::new(),
        };

        self.resolved.lock().unwrap_or_else(PoisonError::into_inner).insert(issue.id.clone(), issue);
        Ok(fact)
    }

    fn resolved(&self, issue: &str) -> Answer<Issue> {
        let resolved = self.resolved.lock().unwrap_or_else(PoisonError::into_inner);
        resolved.get(issue).cloned().ok_or_else(|| unavailable(issue))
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
