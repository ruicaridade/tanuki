use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::text;

text!(pub Handle(3..=254, trim, lowercase) matching r"^([+][1-9][0-9]{6,14}|[^@\s]+@[^@\s]+[.][^@\s]+)$");

#[schema]
pub struct ImessageDetail {
    pub bots: Vec<ImessageBotListItem>,
    pub accounts: Vec<ImessageAccountListItem>,
}

#[schema]
pub struct ImessageBotListItem {
    pub name: String,
    pub display_name: String,
    pub ready: bool,
    pub problem: Option<String>,
}

#[schema]
pub struct ImessageAccountListItem {
    pub handle: String,
    pub linked_at: DateTime<Utc>,
}

#[schema]
pub struct ImessageLinkCreate {
    pub handle: Handle,
}

#[schema]
pub struct ImessageLinkDetail {
    pub number: String,
    pub text: String,
    pub expires_at: DateTime<Utc>,
}
