use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::text;

text!(pub Handle(3..=254, trim, lowercase) matching r"^([+][1-9][0-9]{6,14}|[^@\s]+@[^@\s]+[.][^@\s]+)$");
text!(pub SpaceId(1..=64) matching r"^pho_spc_[0-9a-z]+$");
text!(pub LineId(1..=64) matching r"^pho_usr_[0-9a-z]+$");
text!(pub MessageText(1..=32_000));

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

#[schema]
pub struct ImessageCreate {
    #[schemars(description = "The space_id of a private chat you're in")]
    pub space_id: SpaceId,
    #[schemars(description = "The line_id that chat runs on")]
    pub line_id: LineId,
    #[schemars(description = "The message. Bold, italic and strikethrough Markdown is shown")]
    pub text: MessageText,
}

#[schema]
pub struct ImessageQueued {
    pub space_id: SpaceId,
}
