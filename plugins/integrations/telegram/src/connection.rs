use std::sync::LazyLock;

use garde::Validate;
use regex::Regex;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{5,20}:[A-Za-z0-9_-]{30,64}$").expect("a valid pattern"));

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct BotToken(SecretString);

impl BotToken {
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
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

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct TelegramCredential {
    pub bot_token: BotToken,
}
