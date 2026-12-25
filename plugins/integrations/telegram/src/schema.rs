use chrono::{DateTime, Utc};
use tanuki::prelude::*;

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
