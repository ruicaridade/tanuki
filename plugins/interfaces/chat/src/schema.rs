use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::ActivityEntry;
use tanuki::schema::control::WaitingApproval;
use tanuki::schema::text::text;
use tanuki::stored_by_name;
use utoipa::IntoParams;

text!(pub ThreadTitle(1..=100, trim));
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
pub struct ThreadFilter {
    #[serde(default)]
    pub archived: bool,
    pub before: Option<Uuid>,
    #[serde(default)]
    #[garde(length(chars, max = 100))]
    pub search: String,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MessageFilter {
    pub before: Option<Uuid>,
}

#[schema]
pub struct ThreadListItem {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub title: String,
    pub archived: bool,
    pub status: ThreadStatus,
    pub awaiting_approval: bool,
    pub last_message_id: Uuid,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct ThreadPatch {
    pub title: Option<ThreadTitle>,
    pub archived: Option<bool>,
    pub acknowledge_message_id: Option<Uuid>,
}

#[schema]
pub struct ThreadDetail {
    pub thread: ThreadListItem,
    pub messages: Vec<ChatMessageListItem>,
    pub approvals: Vec<WaitingApproval>,
}

#[schema]
pub struct ChatMessageCreate {
    pub thread_id: Option<Uuid>,
    pub text: ChatText,
}

#[schema]
pub struct ChatMessageListItem {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
    pub outcome: Option<String>,
    pub reply: Option<String>,
    pub stopped: bool,
    pub activity: Option<Vec<ActivityEntry>>,
}
