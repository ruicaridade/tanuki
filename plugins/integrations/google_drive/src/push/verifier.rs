use std::time::{Duration, Instant};

use jsonwebtoken::jwk::{Jwk, JwkSet};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::Deserialize;
use tanuki::clock::utc_now;
use tanuki::http::RequestError;
use tanuki::prelude::*;
use tokio::sync::Mutex;

use crate::errors::WatchError;
use crate::google::Endpoints;
use crate::schema::GoogleDriveNotifications;

const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
const REQUIRED_CLAIMS: [&str; 4] = ["exp", "aud", "iss", "sub"];
const KEY_LIFETIME: Duration = Duration::from_mins(30);
const REFRESH_INTERVAL: Duration = Duration::from_mins(1);

pub struct PushVerifier {
    http: Client,
    url: String,
    known: Mutex<Option<KnownKeys>>,
}

struct KnownKeys {
    keys: JwkSet,
    fetched_at: Instant,
}

#[derive(Deserialize)]
struct Identity {
    iat: i64,
    email: String,
    email_verified: bool,
}

impl PushVerifier {
    pub fn new(http: Client, endpoints: &Endpoints) -> Self {
        Self { http, url: endpoints.certificates.clone(), known: Mutex::default() }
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
        let header = decode_header(token).map_err(|_| RequestError::Unauthenticated)?;
        let key = self.key(&header.kid.ok_or(RequestError::Unauthenticated)?).await?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.leeway = 0;
        validation.validate_nbf = true;
        validation.set_audience(&[notifications.audience.as_str()]);
        validation.set_issuer(&ISSUERS);
        validation.set_required_spec_claims(&REQUIRED_CLAIMS);

        let identity = DecodingKey::from_jwk(&key)
            .and_then(|key| decode::<Identity>(token, &key, &validation))
            .map_err(|_| RequestError::Unauthenticated)?
            .claims;
        let is_sender = identity.email_verified
            && identity.email == *notifications.service_account
            && identity.iat <= utc_now().timestamp();

        if !is_sender {
            return Err(RequestError::Unauthenticated.into());
        }

        Ok(())
    }

    async fn key(&self, id: &str) -> Result<Jwk> {
        let mut known = self.known.lock().await;
        let is_usable = known.as_ref().is_some_and(|known| {
            let age = known.fetched_at.elapsed();
            age < REFRESH_INTERVAL || (age < KEY_LIFETIME && known.keys.find(id).is_some())
        });

        if !is_usable {
            *known = Some(KnownKeys { keys: self.fetch().await?, fetched_at: Instant::now() });
        }

        let found = known.as_ref().and_then(|known| known.keys.find(id));
        Ok(found.cloned().ok_or(RequestError::Unauthenticated)?)
    }

    async fn fetch(&self) -> Result<JwkSet, WatchError> {
        let answer = self.http.get(&self.url).send().await.and_then(|answer| answer.error_for_status());
        let answer = answer.map_err(|_| WatchError::KeysUnavailable)?;
        answer.json().await.map_err(|_| WatchError::KeysUnavailable)
    }
}
