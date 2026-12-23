use std::sync::LazyLock;

use garde::Validate;
use regex::Regex;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tanuki::prelude::*;
use tanuki::secrets::Password;

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{5,20}:[A-Za-z0-9_-]{30,64}$").expect("a valid pattern"));

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct BotToken(SecretString);

impl BotToken {
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }

    pub fn webhook_secret(&self) -> String {
        hex::encode(Sha256::digest(format!("tanuki telegram webhook\n{}", self.expose())))
    }

    pub fn signed(&self, secret: &[u8]) -> bool {
        self.webhook_secret().as_bytes().ct_eq(secret).into()
    }
}

impl TryFrom<SecretString> for BotToken {
    type Error = &'static str;

    fn try_from(token: SecretString) -> Result<Self, Self::Error> {
        if TOKEN.is_match(token.expose_secret()) {
            return Ok(Self(token));
        }

        Err("must be a bot token from @BotFather, such as 123456789:AAE…")
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct TelegramCredential {
    #[schemars(with = "Password", description = "The bot's token from @BotFather in Telegram")]
    pub bot_token: BotToken,
}
