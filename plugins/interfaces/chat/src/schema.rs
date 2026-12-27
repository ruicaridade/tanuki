use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::ActivityEntry;
use tanuki::schema::control::{TaskStatus, WaitingApproval};
use tanuki::schema::text::text;
use tanuki::stored_by_name;
use utoipa::IntoParams;

text!(pub ChatText(1..=50000, trim));

#[schema]
pub enum ThreadStatus {
    Working,
    NeedsInput,
    Done,
    Failed,
    Idle,
}

stored_by_name!(ThreadStatus);

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ThreadPlace {
    pub audience: MessageAudience,
    #[garde(inner(length(chars, max = 100)))]
    pub team: Option<String>,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ThreadPage {
    pub audience: MessageAudience,
    #[garde(inner(length(chars, max = 100)))]
    pub team: Option<String>,
    pub before: Option<Uuid>,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PreviousPage {
    pub before: Option<Uuid>,
}

#[schema]
pub struct ThreadSummary {
    pub id: Uuid,
    pub status: ThreadStatus,
    pub session_id: Uuid,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct ThreadDetail {
    pub thread: Option<ThreadSummary>,
    pub messages: Vec<ChatMessageListItem>,
    pub approvals: Vec<WaitingApproval>,
}

#[schema]
pub struct PreviousThreadListItem {
    pub id: Uuid,
    pub title: String,
    pub last_message_id: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct ChatMessageCreate {
    pub text: ChatText,
}

#[schema]
pub struct ChatMessageListItem {
    pub id: Uuid,
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub person: Option<String>,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
    pub outcome: Option<String>,
    pub failure: Option<String>,
    pub replies: Vec<ChatReplyListItem>,
    pub stopped: bool,
    pub answered_by: Option<Uuid>,
    pub activity: Option<Vec<ActivityEntry>>,
    pub tasks: Vec<TeammateTaskListItem>,
}

#[schema]
pub struct ChatReplyListItem {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
}

#[schema]
pub struct TeammateTaskListItem {
    pub id: Uuid,
    pub bot: String,
    pub bot_display_name: String,
    pub text: String,
    pub status: TaskStatus,
    pub result: Option<String>,
    pub awaiting_approval: bool,
}
