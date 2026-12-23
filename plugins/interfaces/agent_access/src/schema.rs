use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageStatus, BotMessageText, BotSessionId};
use tanuki::text;

text!(pub AgentTokenName(1..=100, trim));

#[schema]
pub struct AgentTokenCreate {
    pub name: AgentTokenName,
    #[garde(range(min = 1, max = 365))]
    pub days: u16,
}

#[schema]
pub struct AgentTokenListItem {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[schema]
pub struct AgentTokenSecret {
    pub id: Uuid,
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

#[schema]
pub struct ReachableBots {
    pub bots: Vec<ReachableBot>,
}

#[schema]
pub struct ReachableBot {
    pub name: String,
    pub display_name: String,
    pub description: String,
}

#[schema]
pub struct AgentMessage {
    #[schemars(description = "The bot's name from list_bots")]
    pub bot: String,
    #[schemars(description = "What to tell the bot, with everything it needs to know")]
    pub text: BotMessageText,
    #[serde(default)]
    #[schemars(description = "The conversation_id of an earlier answer, to continue that conversation")]
    pub conversation_id: Option<BotSessionId>,
}

#[schema]
pub struct ReplyQuery {
    #[schemars(description = "The bot the message went to")]
    pub bot: String,
    #[schemars(description = "The message_id that message_bot returned")]
    pub message_id: Uuid,
}

#[schema]
pub struct AgentReply {
    pub bot: String,
    pub message_id: Uuid,
    pub conversation_id: String,
    pub status: BotMessageStatus,
    pub text: Option<String>,
    pub reason: Option<String>,
    pub awaiting_approval: bool,
    pub approval_page: Option<String>,
}
