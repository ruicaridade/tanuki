use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::MessageRole;
use tanuki::schema::bot::BotSessionId;
use tanuki::schema::text::text;
use tanuki::stored_by_name;
use utoipa::IntoParams;

text!(pub SearchWords(1..=500, trim));
text!(pub FactText(1..=500, trim));
text!(pub SelectStatement(1..=4096, trim));

#[schema]
pub enum TranscriptRole {
    Request,
    Response,
}

stored_by_name!(TranscriptRole);

impl From<MessageRole> for TranscriptRole {
    fn from(role: MessageRole) -> Self {
        match role {
            MessageRole::Request => Self::Request,
            MessageRole::Response => Self::Response,
        }
    }
}

#[schema]
pub enum Speaker {
    Person,
    Bot,
}

stored_by_name!(Speaker);

#[schema]
pub struct TranscriptSearch {
    #[schemars(description = "Words to look for, as in a web search; quote a phrase to match it exactly.")]
    pub query: SearchWords,
    #[serde(default = "search_limit")]
    #[garde(range(min = 1, max = 25))]
    pub limit: i64,
}

#[schema]
pub struct TranscriptRead {
    pub conversation_id: BotSessionId,
    #[serde(default)]
    #[garde(range(min = 0))]
    #[schemars(description = "Position of the first message to read.")]
    pub start: i32,
    #[serde(default = "read_count")]
    #[garde(range(min = 1, max = 50))]
    pub count: i64,
}

#[schema]
pub struct MemoryQuery {
    pub sql: SelectStatement,
    #[garde(length(chars, max = 100))]
    pub conversation_id: Option<String>,
    #[schemars(description = "Include messages from this time.")]
    pub since: Option<DateTime<Utc>>,
    #[schemars(description = "Exclude messages from this time.")]
    pub before: Option<DateTime<Utc>>,
}

#[schema]
pub struct ReactionDetail {
    pub actor_id: String,
    pub emoji: String,
    pub added: bool,
    pub occurred_at: DateTime<Utc>,
}

#[schema]
pub struct TranscriptMatch {
    pub conversation_id: String,
    pub position: i32,
    pub role: TranscriptRole,
    pub said_by: Option<Speaker>,
    pub occurred_at: DateTime<Utc>,
    pub excerpt: String,
    pub reactions: Vec<ReactionDetail>,
}

#[schema]
pub struct TranscriptMessage {
    pub position: i32,
    pub role: TranscriptRole,
    pub said_by: Option<Speaker>,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
    pub reactions: Vec<ReactionDetail>,
}

#[schema]
pub struct TranscriptExcerpt {
    pub conversation_id: String,
    pub total: i64,
    pub lines: Vec<TranscriptMessage>,
}

#[schema]
pub struct TeamSearch {
    #[schemars(
        description = "Words to look for, as in a web search. Leave out to see the latest work, newest first."
    )]
    pub query: Option<SearchWords>,
    #[serde(default = "team_limit")]
    #[garde(range(min = 1, max = 20))]
    pub limit: i64,
}

#[schema]
pub struct TeamWork {
    pub team: String,
    #[schemars(description = "The handle of the bot that did the work")]
    pub bot: String,
    pub asked: String,
    pub answered: String,
    pub occurred_at: DateTime<Utc>,
}

#[schema]
pub struct FactSearch {
    #[schemars(description = "Words to look for. Leave out to list every fact, newest first.")]
    pub query: Option<SearchWords>,
}

#[schema]
pub struct FactCreate {
    #[schemars(
        description = "One fact in a short sentence, as in \"Prefers short answers without bullet points.\""
    )]
    pub text: FactText,
}

#[schema]
pub struct FactTarget {
    #[schemars(description = "The fact's id, as search_user_facts returns it.")]
    pub id: Uuid,
}

#[schema]
pub struct FactDetail {
    pub id: Uuid,
    pub text: String,
    pub learned_at: DateTime<Utc>,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MemoryFilter {
    #[serde(default)]
    #[garde(length(chars, max = 500))]
    pub search: String,
    #[garde(length(chars, max = 100))]
    pub conversation: Option<String>,
    pub before: Option<Uuid>,
}

#[schema]
pub struct MemoryListItem {
    pub id: Uuid,
    pub conversation_id: String,
    pub position: i32,
    pub role: TranscriptRole,
    pub text: String,
    pub occurred_at: DateTime<Utc>,
}

fn team_limit() -> i64 {
    5
}

fn search_limit() -> i64 {
    10
}

fn read_count() -> i64 {
    20
}
