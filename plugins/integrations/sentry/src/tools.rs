use tanuki::prelude::*;

use crate::events::{IssueAssigned, IssueStatusChanged, NoteAdded};
use crate::issues::SentryIssues;
use crate::schema::{
    EventDetail, EventListItem, EventRead, IssueAssign, IssueDetail, IssueEvents, IssueListItem, IssueRead,
    IssueSearch, IssueStatusUpdate, NoteCreate, NoteDetail, ProjectListItem,
};

pub struct SentryReadTool {
    issues: Arc<SentryIssues>,
}

#[tools("sentry", external_write = false)]
impl SentryReadTool {
    pub fn new(issues: Arc<SentryIssues>) -> Self {
        Self { issues }
    }

    #[tool("List the Sentry projects you can see.")]
    async fn list_sentry_projects(&self) -> Result<Vec<ProjectListItem>> {
        Ok(self.issues.list_projects().await?)
    }

    #[tool(
        "Search Sentry issues with Sentry's query syntax, as is:unresolved level:error \
        or a message fragment. Returns issues with their short ids and links."
    )]
    async fn search_sentry_issues(&self, search: IssueSearch) -> Result<Vec<IssueListItem>> {
        Ok(self.issues.search(&search).await?)
    }

    #[tool(
        "Read a Sentry issue with one of its events: stack trace with in-app source lines, tags, \
        release, environment and the latest breadcrumbs."
    )]
    async fn read_sentry_issue(&self, read: IssueRead) -> Result<IssueDetail> {
        Ok(self.issues.read(&read).await?)
    }

    #[tool("List a Sentry issue's recent events, newest first.")]
    async fn list_sentry_issue_events(&self, request: IssueEvents) -> Result<Vec<EventListItem>> {
        Ok(self.issues.list_events(&request).await?)
    }

    #[tool("Read one Sentry event by project and event id, trimmed like read_sentry_issue.")]
    async fn read_sentry_event(&self, read: EventRead) -> Result<EventDetail> {
        Ok(self.issues.read_event(&read).await?)
    }
}

pub struct SentryWriteTool {
    issues: Arc<SentryIssues>,
    connection_id: Uuid,
    organization: String,
}

#[tools("sentry")]
impl SentryWriteTool {
    pub fn new(issues: Arc<SentryIssues>, connection_id: Uuid, organization: String) -> Self {
        Self { issues, connection_id, organization }
    }

    #[tool(
        "Resolve, unresolve or ignore a Sentry issue. Ignored issues come back if they escalate. \
        Change an issue only when someone asks."
    )]
    async fn set_sentry_issue_status(
        &self,
        context: &ToolContext,
        update: IssueStatusUpdate,
    ) -> Result<IssueListItem> {
        let issue = self.issues.update_status(&update).await?;
        let changed = IssueStatusChanged {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            organization: self.organization.clone(),
            issue: issue.reference(),
            status: update.status.to_string(),
            changed_by: context.initiator_user_id,
        };

        context.events.emit(changed).await?;
        Ok(issue)
    }

    #[tool(
        "Assign a Sentry issue to a member or team, or unassign it. Change an issue only when someone asks."
    )]
    async fn assign_sentry_issue(
        &self,
        context: &ToolContext,
        assignment: IssueAssign,
    ) -> Result<IssueListItem> {
        let issue = self.issues.assign(&assignment).await?;
        let assigned = IssueAssigned {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            organization: self.organization.clone(),
            issue: issue.reference(),
            assignee: assignment.assignee.map(Into::into),
            assigned_by: context.initiator_user_id,
        };

        context.events.emit(assigned).await?;
        Ok(issue)
    }

    #[tool("Add a note to a Sentry issue's activity. Post only when someone asks.")]
    async fn add_sentry_note(&self, context: &ToolContext, note: NoteCreate) -> Result<NoteDetail> {
        let created = self.issues.add_note(&note).await?;
        let key = format!("sentry.note.added:{}:{}", self.connection_id, created.id);
        let added = NoteAdded {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            organization: self.organization.clone(),
            issue: created.issue.reference(),
            note_id: created.id.clone(),
            added_by: context.initiator_user_id,
        };

        context.events.emit(added.keyed(key)).await?;
        Ok(created)
    }
}
