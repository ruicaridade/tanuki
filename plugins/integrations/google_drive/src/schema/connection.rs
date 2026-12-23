use garde::Validate;
use jsonwebtoken::EncodingKey;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tanuki::secrets::Password;

use crate::schema::{GoogleEmail, GoogleId};

const CLIENT_EMAIL: &str = "The service account's email, client_email in its JSON key";
const PRIVATE_KEY: &str = "private_key in the JSON key, the PEM block with its line breaks";
const NOTIFICATIONS: &str = "Optional replacement for polling. Use a dedicated Pub/Sub topic and push \
    subscription, with the push token audience and service account email";
const SUBJECT: &str = "A Google Workspace user for the service account to act as through domain-wide \
    delegation, which an admin grants its client id with the drive.readonly scope, or the drive scope for \
    connections that aren't read-only; null to act as the service account itself, which sees only what's \
    shared with its email";
const READ_ONLY: &str = "Offer only read tools, so bots can't create documents or comment";
const DRIVES: &str = "Shared drive ids the bot may use; with none and all_drives off, it can use nothing";
const ALL_DRIVES: &str = "Let the bot use everything the connection can see, including My Drive and files \
    shared with it, instead of only the listed shared drives";

text!(pub PrivateKeyId(1..=100) matching r"^[A-Za-z0-9]{1,100}$");
text!(pub PushTopic(1..=500) matching r"^projects/[a-z0-9-]+/topics/[A-Za-z][A-Za-z0-9_.~%+-]+$");
text!(pub PushSubscription(1..=500) matching r"^projects/[a-z0-9-]+/subscriptions/[A-Za-z][A-Za-z0-9_.~%+-]+$");
text!(pub PushAudience(1..=500));

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct PrivateKey(pub EncodingKey);

impl TryFrom<SecretString> for PrivateKey {
    type Error = &'static str;

    fn try_from(pem: SecretString) -> Result<Self, Self::Error> {
        EncodingKey::from_rsa_pem(pem.expose_secret().as_bytes())
            .map(Self)
            .map_err(|_| "must be the service account's PEM private key")
    }
}

#[derive(Clone, Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveCredential {
    #[schemars(title = "Service account email", description = CLIENT_EMAIL)]
    pub client_email: GoogleEmail,
    #[schemars(description = "private_key_id in the JSON key")]
    pub private_key_id: PrivateKeyId,
    #[schemars(with = "Password", description = PRIVATE_KEY)]
    pub private_key: PrivateKey,
}

#[schema]
pub struct GoogleDriveNotifications {
    pub topic: PushTopic,
    pub subscription: PushSubscription,
    pub audience: PushAudience,
    pub service_account: GoogleEmail,
}

#[schema]
pub struct GoogleDriveSettings {
    #[schemars(title = "Use Google Workspace push instead of polling", description = NOTIFICATIONS)]
    pub notifications: Option<GoogleDriveNotifications>,
    #[schemars(title = "Delegated user email", description = SUBJECT)]
    pub subject: Option<GoogleEmail>,
    #[serde(default = "read_only")]
    #[schemars(description = READ_ONLY)]
    pub read_only: bool,
}

fn read_only() -> bool {
    true
}

#[schema]
#[derive(Default)]
pub struct GoogleDriveBotSettings {
    #[serde(default)]
    #[schemars(title = "Shared drive IDs", description = DRIVES)]
    pub drives: Vec<GoogleId>,
    #[serde(default)]
    #[schemars(title = "Allow all drives", description = ALL_DRIVES)]
    pub all_drives: bool,
}

impl GoogleDriveBotSettings {
    pub fn allows(&self, drive: Option<&str>) -> bool {
        self.all_drives || drive.is_some_and(|drive| self.drives.iter().any(|allowed| **allowed == *drive))
    }

    pub fn allows_any(&self) -> bool {
        self.all_drives || !self.drives.is_empty()
    }
}
