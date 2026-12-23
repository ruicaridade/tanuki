use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use tanuki::http::RequestError;
use tanuki::prelude::*;
use tanuki::tokens::{Algorithm, SigningKeys, TokenError, TokenRules};

use crate::errors::WatchError;
use crate::google::Endpoints;
use crate::schema::GoogleDriveNotifications;

const KEY_LIFETIME: Duration = Duration::from_mins(30);
const REFRESH_INTERVAL: Duration = Duration::from_mins(1);
const RETRY_INTERVAL: Duration = Duration::from_secs(10);

pub struct PushVerifier {
    keys: SigningKeys,
    url: String,
}

#[derive(Deserialize)]
struct Sender {
    email: String,
    email_verified: bool,
}

impl PushVerifier {
    pub fn new(http: Client, endpoints: &Endpoints) -> Self {
        let keys = SigningKeys::new(http, KEY_LIFETIME, REFRESH_INTERVAL, RETRY_INTERVAL);
        Self { keys, url: endpoints.certificates.clone() }
    }

    pub async fn verify(
        &self,
        authorization: Option<&str>,
        notifications: &GoogleDriveNotifications,
    ) -> Result {
        let token = authorization
            .and_then(|header| header.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token)
            .ok_or(RequestError::Unauthenticated)?;
        let rules = TokenRules {
            issuers: &["https://accounts.google.com", "accounts.google.com"],
            audience: notifications.audience.as_str(),
            algorithms: &[Algorithm::RS256],
            required: &["exp", "iat", "aud", "iss", "sub"],
            leeway: Duration::ZERO,
        };

        let claims = self.keys.verify(&self.url, token, &rules).await.map_err(refuse)?;
        let sender: Sender =
            serde_json::from_value(Value::Object(claims)).map_err(|_| RequestError::Unauthenticated)?;

        if !sender.email_verified || sender.email != *notifications.service_account {
            return Err(RequestError::Unauthenticated.into());
        }

        Ok(())
    }
}

fn refuse(error: TokenError) -> Error {
    match error {
        TokenError::ProviderUnavailable(_) => WatchError::KeysUnavailable.into(),
        _ => RequestError::Unauthenticated.into(),
    }
}
