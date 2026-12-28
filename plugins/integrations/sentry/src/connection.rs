use garde::Validate;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::Value;
use tanuki_plugin::protocol::PluginContext;
use tanuki_plugin::{Refusal, Result, parse};
use url::Url;
use uuid::Uuid;

use crate::schema::{RuleLabel, Slug};

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryCredential {
    #[garde(custom(header_safe))]
    pub token: SecretString,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryConnectionSettings {
    pub organization: Slug,
    #[serde(default = "sentry_io")]
    #[garde(custom(web_address))]
    pub base_url: Url,
    #[serde(default = "yes")]
    pub read_only: bool,
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryBotSettings {
    #[serde(default)]
    pub projects: Vec<Slug>,
}

impl SentryBotSettings {
    pub fn allows(&self, project: &str) -> bool {
        self.projects.is_empty() || self.projects.iter().any(|allowed| **allowed == *project)
    }
}

#[derive(Clone, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SentryWebhook {
    #[garde(custom(header_safe))]
    pub client_secret: SecretString,
    pub installation_id: Uuid,
    pub organization: Slug,
    #[serde(default = "sentry_io")]
    #[garde(custom(web_address))]
    pub base_url: Url,
    pub regression_rule: Option<RuleLabel>,
}

impl SentryWebhook {
    pub fn serves(&self, settings: &SentryConnectionSettings) -> bool {
        let address = |url: &Url| url.as_str().trim_end_matches('/').to_owned();
        self.organization == settings.organization && address(&self.base_url) == address(&settings.base_url)
    }
}

pub struct Assignment {
    pub connection_id: Uuid,
    pub credential: SentryCredential,
    pub settings: SentryConnectionSettings,
    pub bot_settings: SentryBotSettings,
}

impl Assignment {
    pub fn read(context: &PluginContext) -> Result<Self> {
        let held = context.connection.as_ref();
        let held = held.ok_or_else(|| Refusal::refused("this bot has no Sentry connection"))?;

        Ok(Self {
            connection_id: held.id,
            credential: parse(Value::Object(held.credential.clone()))?,
            settings: parse(Value::Object(held.settings.clone()))?,
            bot_settings: parse(Value::Object(held.bot_settings.clone()))?,
        })
    }
}

fn yes() -> bool {
    true
}

fn sentry_io() -> Url {
    Url::parse("https://sentry.io").expect("a valid address")
}

fn header_safe(secret: &SecretString, (): &()) -> garde::Result {
    let secret = secret.expose_secret();

    if secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(garde::Error::new("must be printable ASCII with no spaces"));
    }

    Ok(())
}

fn web_address(url: &Url, (): &()) -> garde::Result {
    if url.scheme() == "https" { Ok(()) } else { Err(garde::Error::new("must be an https address")) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tanuki_plugin::parse;

    use super::{SentryConnectionSettings, SentryWebhook};

    fn webhook(base_url: &str) -> SentryWebhook {
        let webhook = json!({
            "client_secret": "secret", "installation_id": uuid(), "organization": "acme", "base_url": base_url,
        });
        parse(webhook).unwrap()
    }

    fn uuid() -> &'static str {
        "019b0000-0000-7000-8000-000000000001"
    }

    #[test]
    fn a_webhook_serves_only_its_own_server_and_organization() {
        let serves = |base_url: &str, organization: &str| {
            let settings = json!({ "organization": organization, "base_url": base_url });
            webhook("https://de.sentry.io").serves(&parse(settings).unwrap())
        };

        assert!(serves("https://de.sentry.io/", "acme"));
        assert!(!serves("https://sentry.example.org", "acme"));
        assert!(!serves("https://sentry.io", "acme"));
        assert!(!serves("https://de.sentry.io", "other"));
    }

    #[test]
    fn a_server_address_uses_https() {
        let settings = json!({ "organization": "acme", "base_url": "http://sentry.example.org" });
        assert!(parse::<SentryConnectionSettings>(settings).is_err());
    }
}
