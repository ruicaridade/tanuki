use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::schema::bot::BotName;
use crate::schema::identity::{UserEmail, VerifiedIdentity};
use crate::schema::schema;
use crate::stored_by_name;

const LEVELS: &str = "use: talk to the bot and start its turns; \
    edit: also change the bot, its profile and its subscriptions; \
    owner: also give and take away access, and delete the bot";

#[schema]
#[schemars(description = LEVELS)]
pub enum BotAccessLevel {
    Use,
    Edit,
    Owner,
}

stored_by_name!(BotAccessLevel);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnInitiator {
    pub user_id: Option<Uuid>,
    pub identity: Option<VerifiedIdentity>,
}

#[schema]
pub struct BotGrantCreate {
    pub email: UserEmail,
    pub level: BotAccessLevel,
}

#[schema]
pub struct BotOpennessUpdate {
    pub open_to_everyone: bool,
}

#[schema]
pub struct BotGrantListItem {
    pub email: String,
    pub level: BotAccessLevel,
    pub granted_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[schema]
pub struct BotBuilderGrant {
    #[schemars(description = "Handle of the bot to share")]
    pub bot: BotName,
    #[schemars(description = "Work email of the person to give access to")]
    pub email: UserEmail,
    pub level: BotAccessLevel,
}

#[schema]
pub struct BotBuilderRevoke {
    #[schemars(description = "Handle of the bot to take access to away")]
    pub bot: BotName,
    #[schemars(description = "Work email of the person losing access")]
    pub email: UserEmail,
}

#[schema]
pub struct BotBuilderAccess {
    #[schemars(description = "Handle of the bot whose access to list")]
    pub bot: BotName,
}
