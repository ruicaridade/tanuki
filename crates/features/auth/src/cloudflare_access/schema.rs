use garde::Validate;
use serde::Deserialize;
use tanuki::Result;
use tanuki::schema::identity::{IdentitySubject, UserEmail};
use tanuki::text;

use crate::cloudflare_access::errors::AccessError;

text!(pub AccessTeam(1..=63) matching r"^[a-z0-9][a-z0-9-]{0,62}$");
text!(pub AccessHostname(1..=253) matching r"^[a-z0-9.-]+$");
text!(pub AccessAudience(64..=64) matching r"^[a-f0-9]{64}$");

#[derive(Clone, Debug, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct AccessApplication {
    pub(crate) team: AccessTeam,
    pub(crate) hostname: AccessHostname,
    pub(crate) audience: AccessAudience,
}

impl AccessApplication {
    pub fn new(team: &str, hostname: &str, audience: &str) -> Result<Self> {
        Ok(Self {
            team: team.parse().map_err(AccessError::InvalidApplication)?,
            hostname: hostname.parse().map_err(AccessError::InvalidApplication)?,
            audience: audience.parse().map_err(AccessError::InvalidApplication)?,
        })
    }

    pub fn issuer(&self) -> String {
        format!("https://{}.cloudflareaccess.com", self.team.as_str())
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AccessToken {
    App(AccessClaims),
}

#[derive(Debug, Deserialize)]
pub struct AccessClaims {
    pub sub: IdentitySubject,
    pub email: UserEmail,
}
