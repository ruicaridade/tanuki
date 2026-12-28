use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Serialize)]
pub struct TelegramDetail {
    pub bots: Vec<TelegramBotListItem>,
    pub accounts: Vec<TelegramAccountListItem>,
}

#[derive(Serialize)]
pub struct TelegramBotListItem {
    pub name: String,
    pub display_name: String,
    pub username: Option<String>,
    pub problem: Option<String>,
}

#[derive(Serialize)]
pub struct TelegramAccountListItem {
    pub telegram_id: String,
    pub name: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct TelegramLinkDetail {
    pub url: String,
    pub expires_at: DateTime<Utc>,
}
