use std::mem::take;

use chrono::{DateTime, Utc};
use garde::Validate;
use jsonwebtoken::EncodingKey;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::Value;
use tanuki_plugin::protocol::{ConnectionCheck, PluginConnection};
use tanuki_plugin::{Refusal, parse};
use uuid::Uuid;

use crate::errors::Result;
use crate::schema::text::text;
use crate::schema::{GoogleEmail, GoogleId};

text!(pub PrivateKeyId(1..=100) matching r"^[A-Za-z0-9]{1,100}$");
text!(pub PushTopic(1..=500) matching r"^projects/[a-z0-9-]+/topics/[A-Za-z][A-Za-z0-9_.~%+-]+$");
text!(pub PushSubscription(1..=500) matching r"^projects/[a-z0-9-]+/subscriptions/[A-Za-z][A-Za-z0-9_.~%+-]+$");
text!(pub PushAudience(1..=500));

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct PrivateKey(pub EncodingKey);

impl TryFrom<SecretString> for PrivateKey {
    type Error = &'static str;

    fn try_from(pem: SecretString) -> std::result::Result<Self, Self::Error> {
        EncodingKey::from_rsa_pem(pem.expose_secret().as_bytes())
            .map(Self)
            .map_err(|_| "must be the service account's PEM private key")
    }
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveCredential {
    pub client_email: GoogleEmail,
    pub private_key_id: PrivateKeyId,
    pub private_key: PrivateKey,
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveNotifications {
    pub topic: PushTopic,
    pub subscription: PushSubscription,
    pub audience: PushAudience,
    pub service_account: GoogleEmail,
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveSettings {
    pub notifications: Option<GoogleDriveNotifications>,
    pub subject: Option<GoogleEmail>,
    #[serde(default = "read_only")]
    pub read_only: bool,
}

fn read_only() -> bool {
    true
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveBotSettings {
    #[serde(default)]
    pub drives: Vec<GoogleId>,
    #[serde(default)]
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

pub struct Connection {
    pub id: Uuid,
    pub credential: GoogleDriveCredential,
    pub settings: GoogleDriveSettings,
    updated_at: Option<DateTime<Utc>>,
}

pub struct Assignment {
    pub connection: Connection,
    pub bot_settings: GoogleDriveBotSettings,
    assigned_at: Option<DateTime<Utc>>,
}

impl Connection {
    pub fn read(held: PluginConnection) -> Result<Self> {
        Ok(Self {
            id: held.id,
            credential: parse(Value::Object(held.credential))?,
            settings: parse(Value::Object(held.settings))?,
            updated_at: held.updated_at,
        })
    }

    pub fn to_check(check: ConnectionCheck) -> Result<Self> {
        let (credential, settings) = (Value::Object(check.credential), Value::Object(check.settings));
        Ok(Self {
            id: Uuid::new_v4(),
            credential: parse(credential)?,
            settings: parse(settings)?,
            updated_at: None,
        })
    }

    pub fn updated_at(&self) -> Result<DateTime<Utc>> {
        dated(self.updated_at)
    }
}

impl Assignment {
    pub fn read(mut held: PluginConnection) -> Result<Self> {
        let bot_settings = parse(Value::Object(take(&mut held.bot_settings)))?;
        let assigned_at = held.assigned_at;
        Ok(Self { connection: Connection::read(held)?, bot_settings, assigned_at })
    }

    pub fn assigned_at(&self) -> Result<DateTime<Utc>> {
        dated(self.assigned_at)
    }
}

fn dated(moment: Option<DateTime<Utc>>) -> Result<DateTime<Utc>> {
    moment.ok_or_else(|| Refusal::new("Tanuki didn't say when the connection changed").into())
}
