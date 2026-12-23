use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha2::Sha256;
use tanuki::prelude::*;
use tanuki_sentry::{Sentry, SentryWebhook};

const SIGNING_KEY: &str = "signing key";
const INSTALLATION: Uuid = Uuid::from_u128(1);

pub fn plugin() -> Sentry {
    Sentry::new(Some(SentryWebhook {
        client_secret: SIGNING_KEY.into(),
        installation_id: INSTALLATION,
        organization: "acme".parse().unwrap(),
        base_url: "https://sentry.io".parse().unwrap(),
        regression_rule: None,
    }))
}

#[derive(Clone, Copy)]
pub struct Change {
    pub issue: &'static str,
    pub project: &'static str,
    pub environment: Option<&'static str>,
    pub substatus: &'static str,
}

impl Change {
    pub const REGRESSED: Self =
        Self { issue: "42", project: "api", environment: Some("production"), substatus: "regressed" };

    pub fn body(self) -> String {
        let body = json!({
            "action": "unresolved",
            "installation": { "uuid": INSTALLATION },
            "data": {
                "issue": {
                    "id": self.issue,
                    "project": { "slug": self.project },
                    "environment": self.environment,
                    "lastSeen": "2026-12-16T12:35:00Z",
                    "status": "unresolved",
                    "substatus": self.substatus,
                },
            },
        });
        body.to_string()
    }
}

pub fn sign(body: &str) -> String {
    let signed = Hmac::<Sha256>::new_from_slice(SIGNING_KEY.as_bytes()).unwrap().chain_update(body);
    hex::encode(signed.finalize().into_bytes())
}
