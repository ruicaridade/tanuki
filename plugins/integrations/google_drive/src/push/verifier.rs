use std::time::Duration;

use jsonwebtoken::dangerous::insecure_decode;
use reqwest::Client;
use serde::Deserialize;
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
pub struct Sender {
    aud: String,
    email: String,
    email_verified: bool,
}

impl Sender {
    pub fn serves(&self, notifications: &GoogleDriveNotifications) -> bool {
        self.email_verified
            && self.aud == *notifications.audience
            && self.email == *notifications.service_account
    }
}

impl PushVerifier {
    pub fn new(http: Client, endpoints: &Endpoints) -> Self {
        let keys = SigningKeys::new(http, KEY_LIFETIME, REFRESH_INTERVAL, RETRY_INTERVAL);
        Self { keys, url: endpoints.certificates.clone() }
    }

    pub async fn verify(&self, authorization: Option<&str>) -> Result<Sender> {
        let token = authorization
            .and_then(|header| header.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token)
            .ok_or(RequestError::Unauthenticated)?;
        let claimed = insecure_decode::<Sender>(token).map_err(|_| RequestError::Unauthenticated)?.claims;
        let rules = TokenRules {
            issuers: &["https://accounts.google.com", "accounts.google.com"],
            audience: &claimed.aud,
            algorithms: &[Algorithm::RS256],
            required: &["exp", "iat", "aud", "iss", "sub"],
            leeway: Duration::ZERO,
        };

        self.keys.verify(&self.url, token, &rules).await.map_err(refuse)?;
        Ok(claimed)
    }
}

fn refuse(error: TokenError) -> Error {
    match error {
        TokenError::ProviderUnavailable(_) => WatchError::KeysUnavailable.into(),
        _ => RequestError::Unauthenticated.into(),
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use axum::{Json, Router, serve};
    use jsonwebtoken::jwk::{Jwk, JwkSet};
    use jsonwebtoken::{EncodingKey, Header, encode};
    use rcgen::{KeyPair, PKCS_RSA_SHA256};
    use serde_json::json;
    use tanuki::clock::utc_now;
    use tanuki::schema::parse;
    use tokio::net::TcpListener;

    use super::*;

    const AUDIENCE: &str = "https://tanuki.example.org/events/google_drive";
    const SENDER: &str = "push@example.org";

    fn key() -> EncodingKey {
        let pem = KeyPair::generate_for(&PKCS_RSA_SHA256).unwrap().serialize_pem();
        EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap()
    }

    fn sign(key: &EncodingKey, issuer: &str) -> String {
        let now = utc_now().timestamp();
        let claims = json!({
            "iss": issuer, "aud": AUDIENCE, "sub": "1", "iat": now, "exp": now + 60,
            "email": SENDER, "email_verified": true,
        });
        let header = Header { kid: Some("key".to_owned()), ..Header::new(Algorithm::RS256) };
        format!("Bearer {}", encode(&header, &claims, key).unwrap())
    }

    fn notifications(audience: &str, service_account: &str) -> GoogleDriveNotifications {
        let notifications = json!({
            "topic": "projects/example-project/topics/drive",
            "subscription": "projects/example-project/subscriptions/drive",
            "audience": audience,
            "service_account": service_account,
        });
        parse(notifications).unwrap()
    }

    #[tokio::test]
    async fn a_verified_push_serves_only_its_own_connection() {
        let trusted = key();
        let mut published = Jwk::from_encoding_key(&trusted, Algorithm::RS256).unwrap();
        published.common.key_id = Some("key".to_owned());

        let keys = JwkSet { keys: vec![published] };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let certificates = format!("http://{}/certificates", listener.local_addr().unwrap());
        let router = Router::new().route("/certificates", get(async move || Json(keys)));
        tokio::spawn(async move { serve(listener, router).await.unwrap() });

        let endpoints = Endpoints { certificates, ..Endpoints::default() };
        let verifier = PushVerifier::new(endpoints.http().unwrap(), &endpoints);
        let verify = async |token: String| verifier.verify(Some(&token)).await.ok();

        assert!(verify(sign(&key(), "accounts.google.com")).await.is_none());
        assert!(verify(sign(&trusted, "example.org")).await.is_none());

        let sender = verify(sign(&trusted, "accounts.google.com")).await.unwrap();
        assert!(sender.serves(&notifications(AUDIENCE, SENDER)));
        assert!(!sender.serves(&notifications("https://other.example.org/events/google_drive", SENDER)));
        assert!(!sender.serves(&notifications(AUDIENCE, "other@example.org")));
    }
}
