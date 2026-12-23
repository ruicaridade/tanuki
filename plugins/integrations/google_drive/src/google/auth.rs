use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use jsonwebtoken::{Algorithm, Header, encode};
use reqwest::{Client, Response, StatusCode};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tanuki::clock::utc_now;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::schema::GoogleDriveCredential;

const ASSERTION_LIFETIME: TimeDelta = TimeDelta::hours(1);
const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";

pub struct ServiceAccount {
    pub connection_id: Uuid,
    pub credential: GoogleDriveCredential,
    pub subject: Option<String>,
    pub scope: &'static str,
}

#[derive(PartialEq, Eq, Hash)]
struct TokenKey {
    connection_id: Uuid,
    private_key_id: String,
    subject: Option<String>,
    scope: &'static str,
}

impl From<&ServiceAccount> for TokenKey {
    fn from(account: &ServiceAccount) -> Self {
        Self {
            connection_id: account.connection_id,
            private_key_id: account.credential.private_key_id.to_string(),
            subject: account.subject.clone(),
            scope: account.scope,
        }
    }
}

#[derive(Clone)]
struct AccessToken {
    token: SecretString,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct Assertion<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub: Option<&'a str>,
}

#[derive(Deserialize)]
struct TokenGrant {
    access_token: SecretString,
    expires_in: i64,
}

#[derive(Default, Deserialize)]
struct TokenRefusal {
    error: Option<String>,
    error_description: Option<String>,
}

pub struct Tokens {
    url: String,
    margin: TimeDelta,
    issued: Mutex<HashMap<TokenKey, AccessToken>>,
}

impl Tokens {
    pub fn new(url: impl Into<String>, margin: TimeDelta) -> Self {
        Self { url: url.into(), margin, issued: Mutex::default() }
    }

    pub async fn get(&self, http: &Client, account: &ServiceAccount) -> Result<SecretString, GoogleError> {
        let key = TokenKey::from(account);

        if let Some(token) = self.fresh(&key) {
            return Ok(token);
        }

        let issued = self.issue(http, account).await?;
        let token = issued.token.clone();
        let mut known = self.issued.lock().unwrap_or_else(PoisonError::into_inner);

        known.retain(|_, issued| issued.expires_at > utc_now());
        known.insert(key, issued);
        Ok(token)
    }

    fn fresh(&self, key: &TokenKey) -> Option<SecretString> {
        let known = self.issued.lock().unwrap_or_else(PoisonError::into_inner);
        let issued = known.get(key).filter(|issued| issued.expires_at - self.margin > utc_now())?;
        Some(issued.token.clone())
    }

    async fn issue(&self, http: &Client, account: &ServiceAccount) -> Result<AccessToken, GoogleError> {
        let issued_at = utc_now();
        let assertion = self.assertion(account, issued_at)?;
        let form = [("grant_type", GRANT_TYPE), ("assertion", &assertion)];

        let response = http.post(&self.url).form(&form).send().await.map_err(|error| GoogleError::Token {
            reason: format!("couldn't reach Google ({})", error.without_url()),
        })?;

        if !response.status().is_success() {
            return Err(GoogleError::Token { reason: refusal(response).await });
        }

        let grant: TokenGrant = response
            .json()
            .await
            .map_err(|_| GoogleError::Token { reason: "Google sent an unexpected response".to_owned() })?;

        let lifetime = TimeDelta::try_seconds(grant.expires_in).unwrap_or(ASSERTION_LIFETIME);
        Ok(AccessToken {
            token: grant.access_token,
            expires_at: issued_at + lifetime.min(ASSERTION_LIFETIME),
        })
    }

    fn assertion(&self, account: &ServiceAccount, now: DateTime<Utc>) -> Result<String, GoogleError> {
        let credential = &account.credential;
        let header =
            Header { kid: Some(credential.private_key_id.to_string()), ..Header::new(Algorithm::RS256) };
        let claims = Assertion {
            iss: &credential.client_email,
            scope: account.scope,
            aud: &self.url,
            iat: now.timestamp(),
            exp: (now + ASSERTION_LIFETIME).timestamp(),
            sub: account.subject.as_deref(),
        };

        encode(&header, &claims, &credential.private_key.0).map_err(|_| GoogleError::Credential)
    }
}

async fn refusal(response: Response) -> String {
    let status = response.status();
    let TokenRefusal { error, error_description } = response.json().await.unwrap_or_default();

    error_description.or(error).unwrap_or_else(|| describe(status))
}

fn describe(status: StatusCode) -> String {
    match status.canonical_reason() {
        Some(reason) => format!("{} {reason}", status.as_u16()),
        None => status.as_u16().to_string(),
    }
}
