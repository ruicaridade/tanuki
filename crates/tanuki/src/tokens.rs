use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt, Limited};
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::jwk::{Jwk, JwkSet, KeyAlgorithm};
use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
use reqwest::{Body, Client, Response, StatusCode};
use tokio::sync::Mutex;

use crate::clock::utc_now;
use crate::schema::JsonObject;

pub use jsonwebtoken::Algorithm;

const DOCUMENT_LIMIT: usize = 512 * 1024;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TokenError {
    #[error("the token isn't a readable JWT")]
    Unreadable,
    #[error("'{0:?}' isn't an accepted signing algorithm")]
    Algorithm(Algorithm),
    #[error("the token names no signing key")]
    NoKey,
    #[error("no signing key matches '{}'", .0.escape_debug())]
    UnknownKey(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    ProviderUnavailable(String),
}

pub struct TokenRules<'a> {
    pub issuers: &'a [&'a str],
    pub audience: &'a str,
    pub algorithms: &'a [Algorithm],
    pub required: &'a [&'a str],
    pub leeway: Duration,
}

pub struct SigningKeys {
    client: Client,
    lifetime: Duration,
    refresh_interval: Duration,
    keys: Refreshed<Arc<JwkSet>, String>,
}

impl SigningKeys {
    pub fn new(
        client: Client,
        lifetime: Duration,
        refresh_interval: Duration,
        retry_interval: Duration,
    ) -> Self {
        Self { client, lifetime, refresh_interval, keys: Refreshed::new(retry_interval) }
    }

    pub async fn verify(
        &self,
        url: &str,
        token: &str,
        rules: &TokenRules<'_>,
    ) -> Result<JsonObject, TokenError> {
        let header = decode_header(token).map_err(|_| TokenError::Unreadable)?;

        if !rules.algorithms.contains(&header.alg) {
            return Err(TokenError::Algorithm(header.alg));
        }

        let key_id = header.kid.ok_or(TokenError::NoKey)?;
        let key = self.find(url, &key_id).await?;
        rules.check(token, header.alg, &key)
    }

    pub async fn are_readable(&self, url: &str) -> bool {
        self.keys.get(self.refresh_interval, self.fetch(url)).await.is_ok()
    }

    async fn find(&self, url: &str, key_id: &str) -> Result<Jwk, TokenError> {
        for max_age in [self.lifetime, self.refresh_interval] {
            let keys = self.keys.get(max_age, self.fetch(url)).await;
            let keys = keys.map_err(TokenError::ProviderUnavailable)?;

            if let Some(key) = keys.find(key_id) {
                return Ok(key.clone());
            }
        }

        Err(TokenError::UnknownKey(key_id.to_owned()))
    }

    async fn fetch(&self, url: &str) -> Result<Arc<JwkSet>, String> {
        let document = read_document(&self.client, url).await?;
        let keys: Option<JwkSet> = serde_json::from_slice(&document).ok();
        let usable = keys.filter(|keys| keys.keys.iter().any(|key| DecodingKey::from_jwk(key).is_ok()));
        usable.map(Arc::new).ok_or_else(|| "the provider's signing keys couldn't be read".to_owned())
    }
}

impl TokenRules<'_> {
    fn check(&self, token: &str, algorithm: Algorithm, key: &Jwk) -> Result<JsonObject, TokenError> {
        let declared = key.common.key_algorithm;

        if declared.is_some_and(|declared| declared != KeyAlgorithm::from(algorithm)) {
            return Err(TokenError::Refused("The signing key is meant for another algorithm".to_owned()));
        }

        let mut validation = Validation::new(algorithm);
        validation.set_issuer(self.issuers);
        validation.set_audience(&[self.audience]);
        validation.set_required_spec_claims(self.required);
        validation.leeway = self.leeway.as_secs();
        validation.validate_nbf = true;

        let key = DecodingKey::from_jwk(key).map_err(refused)?;
        let claims = decode::<JsonObject>(token, &key, &validation).map_err(refused)?.claims;

        if let Some(missing) = self.required.iter().find(|claim| !claims.contains_key(**claim)) {
            return Err(missing_claim(missing));
        }

        let latest = utc_now().timestamp() as f64 + self.leeway.as_secs_f64();
        let issued = claims.get("iat").map(|issued| issued.as_f64());

        match issued {
            Some(None) => Err(TokenError::Refused("Issued At claim (iat) must be a number.".to_owned())),
            Some(Some(issued)) if issued > latest => {
                Err(TokenError::Refused("The token is not yet valid (iat)".to_owned()))
            }
            _ => Ok(claims),
        }
    }
}

fn missing_claim(claim: &str) -> TokenError {
    TokenError::Refused(format!("Token is missing the {claim:?} claim"))
}

fn refused(error: jsonwebtoken::errors::Error) -> TokenError {
    let reason = match error.kind() {
        ErrorKind::ExpiredSignature => "Signature has expired",
        ErrorKind::ImmatureSignature => "The token is not yet valid (nbf)",
        ErrorKind::InvalidAudience => "Audience doesn't match",
        ErrorKind::InvalidIssuer => "Invalid issuer",
        ErrorKind::InvalidSignature => "Signature verification failed",
        ErrorKind::MissingRequiredClaim(claim) => return missing_claim(claim),
        _ => return TokenError::Refused(error.to_string()),
    };
    TokenError::Refused(reason.to_owned())
}

pub async fn read_document(client: &Client, url: &str) -> Result<Bytes, String> {
    let unreadable = || format!("{url} couldn't be read");
    let response = client.get(url).send().await.map_err(|_| unreadable())?;

    match response.status() {
        StatusCode::OK => read_capped(response).await.ok_or_else(unreadable),
        status => Err(format!("{url} answered {}", status.as_u16())),
    }
}

pub async fn read_capped(response: Response) -> Option<Bytes> {
    let body = Limited::new(Body::from(response), DOCUMENT_LIMIT);
    body.collect().await.ok().map(|body| body.to_bytes())
}

pub struct Refreshed<T, E> {
    retry_interval: Duration,
    known: RwLock<Known<T, E>>,
    refreshing: Mutex<()>,
}

struct Known<T, E> {
    value: Option<(T, Instant)>,
    failure: Option<(E, Instant)>,
}

impl<T: Clone, E: Clone> Refreshed<T, E> {
    pub fn new(retry_interval: Duration) -> Self {
        let known = RwLock::new(Known { value: None, failure: None });
        Self { retry_interval, known, refreshing: Mutex::default() }
    }

    pub async fn get(&self, max_age: Duration, fetch: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        if let Some(value) = self.younger_than(max_age) {
            return Ok(value);
        }

        let _refreshing = self.refreshing.lock().await;

        if let Some(value) = self.younger_than(max_age) {
            return Ok(value);
        }

        if let Some(failure) = self.recent_failure() {
            return Err(failure);
        }

        let fetched = fetch.await;
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);

        match &fetched {
            Ok(value) => *known = Known { value: Some((value.clone(), Instant::now())), failure: None },
            Err(failure) => known.failure = Some((failure.clone(), Instant::now())),
        }

        fetched
    }

    fn younger_than(&self, max_age: Duration) -> Option<T> {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        let (value, fetched_at) = known.value.as_ref()?;
        (fetched_at.elapsed() < max_age).then(|| value.clone())
    }

    fn recent_failure(&self) -> Option<E> {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        let (failure, failed_at) = known.failure.as_ref()?;
        (failed_at.elapsed() < self.retry_interval).then(|| failure.clone())
    }
}
