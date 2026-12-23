use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::text;

text!(pub ChatId(1..=20) matching r"^-?[0-9]{1,18}$");
text!(pub MessageText(1..=32_000));

#[schema]
pub struct TelegramDetail {
    pub bots: Vec<TelegramBotListItem>,
    pub accounts: Vec<TelegramAccountListItem>,
}

#[schema]
pub struct TelegramBotListItem {
    pub name: String,
    pub display_name: String,
    pub username: Option<String>,
    pub problem: Option<String>,
}

#[schema]
pub struct TelegramAccountListItem {
    pub telegram_id: String,
    pub name: String,
    pub linked_at: DateTime<Utc>,
}

#[schema]
pub struct TelegramLinkDetail {
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

#[schema]
pub struct TelegramMessageCreate {
    #[schemars(description = "The chat_id of a private chat or group you're in")]
    pub chat_id: ChatId,
    #[serde(default)]
    #[schemars(description = "The topic_id, when the group has topics")]
    pub topic_id: Option<i64>,
    #[schemars(description = "The message, in Markdown")]
    pub text: MessageText,
}

#[schema]
pub struct TelegramMessageQueued {
    pub chat_id: ChatId,
    pub topic_id: Option<i64>,
}
