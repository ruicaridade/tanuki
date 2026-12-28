use serde_json::Value;
use tanuki_plugin::protocol::ResolvedTool;
use tanuki_plugin::{Refusal, Result, Tool, ToolAnswer, ToolCall, tool};

use crate::client::SentryApi;
use crate::connection::Assignment;
use crate::errors::SentryError;
use crate::events::Change;
use crate::issues::SentryIssues;
use crate::schema::{
    EventRead, IssueAssign, IssueEvents, IssueRead, IssueSearch, IssueStatusUpdate, NoInput, NoteCreate,
};

const LIST_PROJECTS: &str = "list_sentry_projects";
const SEARCH: &str = "search_sentry_issues";
const READ_ISSUE: &str = "read_sentry_issue";
const LIST_EVENTS: &str = "list_sentry_issue_events";
const READ_EVENT: &str = "read_sentry_event";
const SET_STATUS: &str = "set_sentry_issue_status";
const ASSIGN: &str = "assign_sentry_issue";
const ADD_NOTE: &str = "add_sentry_note";
const ISSUE: &str = "issue";

pub const READS: [&str; 5] = [LIST_PROJECTS, SEARCH, READ_ISSUE, LIST_EVENTS, READ_EVENT];

pub fn list() -> Vec<Tool> {
    vec![
        tool::<NoInput>(LIST_PROJECTS, "List the Sentry projects you can see."),
        tool::<IssueSearch>(
            SEARCH,
            "Search Sentry issues with Sentry's query syntax, as is:unresolved level:error \
            or a message fragment. Returns issues with their short ids and links.",
        ),
        tool::<IssueRead>(
            READ_ISSUE,
            "Read a Sentry issue with one of its events: stack trace with in-app source lines, tags, \
            release, environment and the latest breadcrumbs.",
        ),
        tool::<IssueEvents>(LIST_EVENTS, "List a Sentry issue's recent events, newest first."),
        tool::<EventRead>(
            READ_EVENT,
            "Read one Sentry event by project and event id, trimmed like read_sentry_issue.",
        ),
        tool::<IssueStatusUpdate>(
            SET_STATUS,
            "Resolve, unresolve or ignore a Sentry issue. Ignored issues come back if they escalate. \
            Change an issue only when someone asks.",
        ),
        tool::<IssueAssign>(
            ASSIGN,
            "Assign a Sentry issue to a member or team, or unassign it. Change an issue only when someone asks.",
        ),
        tool::<NoteCreate>(ADD_NOTE, "Add a note to a Sentry issue's activity. Post only when someone asks."),
    ]
}

pub async fn call(api: &SentryApi, call: &ToolCall) -> Result<ToolAnswer> {
    let (assignment, issues) = open(api, call)?;
    let name = call.name.as_str();

    let (mut answer, change, issue) = match name {
        LIST_PROJECTS => {
            call.read::<NoInput>()?;
            return ToolAnswer::new(&issues.list_projects().await?);
        }
        SEARCH => return ToolAnswer::new(&issues.search(&call.read()?).await?),
        READ_ISSUE => return ToolAnswer::new(&issues.read(&call.read()?).await?),
        LIST_EVENTS => return ToolAnswer::new(&issues.list_events(&call.read()?).await?),
        READ_EVENT => return ToolAnswer::new(&issues.read_event(&call.read()?).await?),
        SET_STATUS => {
            let update: IssueStatusUpdate = call.read()?;
            let issue = issues.changeable(&update.issue, name).await?;
            let issue = issues.update_status(issue, update.status).await?;
            (ToolAnswer::new(&issue)?, Change::Status(update.status.to_string()), issue.reference())
        }
        ASSIGN => {
            let assignment: IssueAssign = call.read()?;
            let assignee: Option<String> = assignment.assignee.map(Into::into);
            let issue = issues.changeable(&assignment.issue, name).await?;
            let issue = issues.assign(issue, assignee.clone()).await?;
            (ToolAnswer::new(&issue)?, Change::Assignee(assignee), issue.reference())
        }
        ADD_NOTE => {
            let note: NoteCreate = call.read()?;
            let issue = issues.changeable(&note.issue, name).await?;
            let created = issues.add_note(issue, &note.text).await?;
            (ToolAnswer::new(&created)?, Change::Note(created.id.clone()), created.issue.reference())
        }
        name => return Err(unknown(name)),
    };

    answer.events.push(change.event(&call.context, &assignment, &issue)?);
    Ok(answer)
}

pub async fn resolve(api: &SentryApi, call: ToolCall) -> Result<Option<ResolvedTool>> {
    if READS.contains(&call.name.as_str()) {
        return Ok(None);
    }

    let (_, issues) = open(api, &call)?;
    let denied = || SentryError::Denied { tool: call.name.clone() };
    let reference = call.arguments.get(ISSUE).and_then(Value::as_str).ok_or_else(denied)?;
    let issue = issues.changeable(reference, &call.name).await?;

    let mut arguments = call.arguments;
    arguments.insert(ISSUE.to_owned(), issue.id.into());
    Ok(Some(ResolvedTool { permission: None, arguments }))
}

fn open(api: &SentryApi, call: &ToolCall) -> Result<(Assignment, SentryIssues)> {
    let name = call.name.as_str();

    if !READS.contains(&name) && ![SET_STATUS, ASSIGN, ADD_NOTE].contains(&name) {
        return Err(unknown(name));
    }

    let assignment = Assignment::read(&call.context)?;

    if assignment.settings.read_only && !READS.contains(&name) {
        return Err(SentryError::ReadOnly.into());
    }

    let client = api.connect(&assignment.credential, &assignment.settings);
    let issues = SentryIssues::new(client, assignment.bot_settings.clone());
    Ok((assignment, issues))
}

fn unknown(name: &str) -> Refusal {
    Refusal::refused(format!("no tool is named {name:?}"))
}
