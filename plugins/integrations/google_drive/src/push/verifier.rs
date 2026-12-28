use jsonwebtoken::jwk::KeyAlgorithm;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::Deserialize;

use crate::clock::utc_now;
use crate::errors::RequestError;
use crate::google::Endpoints;
use crate::push::keys::SigningKeys;
use crate::schema::GoogleDriveNotifications;

const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
const REQUIRED: [&str; 4] = ["exp", "aud", "iss", "sub"];

pub struct PushVerifier {
    keys: SigningKeys,
}

#[derive(Deserialize)]
pub struct Sender {
    aud: String,
    email: String,
    email_verified: bool,
    iat: f64,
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
        Self { keys: SigningKeys::new(http, endpoints.certificates.clone()) }
    }

    pub async fn verify(&self, authorization: Option<&str>) -> Result<Sender, RequestError> {
        let token = authorization
            .and_then(|header| header.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token)
            .ok_or(RequestError::Unauthenticated)?;
        let header = decode_header(token).map_err(|_| RequestError::Unauthenticated)?;
        let key_id = header.kid.filter(|_| header.alg == Algorithm::RS256);
        let key = self.keys.find(&key_id.ok_or(RequestError::Unauthenticated)?).await?;

        if key.common.key_algorithm.is_some_and(|declared| declared != KeyAlgorithm::RS256) {
            return Err(RequestError::Unauthenticated);
        }

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&ISSUERS);
        validation.set_required_spec_claims(&REQUIRED);
        validation.validate_aud = false;
        validation.validate_nbf = true;
        validation.leeway = 0;

        let key = DecodingKey::from_jwk(&key).map_err(|_| RequestError::Unauthenticated)?;
        let sender = decode::<Sender>(token, &key, &validation);
        let sender = sender.map_err(|_| RequestError::Unauthenticated)?.claims;

        if sender.iat > utc_now().timestamp() as f64 {
            return Err(RequestError::Unauthenticated);
        }

        Ok(sender)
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
    use tanuki_plugin::parse;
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
        let verifier = PushVerifier::new(endpoints.http(), &endpoints);
        let verify = async |token: String| verifier.verify(Some(&token)).await.ok();

        assert!(verify(sign(&key(), "accounts.google.com")).await.is_none());
        assert!(verify(sign(&trusted, "example.org")).await.is_none());

        let sender = verify(sign(&trusted, "accounts.google.com")).await.unwrap();
        assert!(sender.serves(&notifications(AUDIENCE, SENDER)));
        assert!(!sender.serves(&notifications("https://other.example.org/events/google_drive", SENDER)));
        assert!(!sender.serves(&notifications(AUDIENCE, "other@example.org")));
    }

    #[tokio::test]
    async fn a_push_without_a_readable_token_is_refused() {
        let endpoints = Endpoints::default();
        let verifier = PushVerifier::new(endpoints.http(), &endpoints);

        for authorization in ["", "Basic abc", "Bearer abc"] {
            let refused = verifier.verify(Some(authorization)).await;
            assert!(matches!(refused, Err(RequestError::Unauthenticated)), "{authorization}");
        }
    }
}
