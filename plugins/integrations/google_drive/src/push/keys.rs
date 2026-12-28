use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use jsonwebtoken::DecodingKey;
use jsonwebtoken::jwk::{Jwk, JwkSet};
use reqwest::{Client, StatusCode};
use tokio::sync::Mutex;

use crate::errors::RequestError;

const LIFETIME: Duration = Duration::from_mins(30);
const REFRESH_INTERVAL: Duration = Duration::from_mins(1);
const RETRY_INTERVAL: Duration = Duration::from_secs(10);
const DOCUMENT_LIMIT: usize = 512 * 1024;

pub struct SigningKeys {
    http: Client,
    url: String,
    known: RwLock<Known>,
    refreshing: Mutex<()>,
}

#[derive(Default)]
struct Known {
    keys: Option<(Arc<JwkSet>, Instant)>,
    failed_at: Option<Instant>,
}

impl SigningKeys {
    pub fn new(http: Client, url: String) -> Self {
        Self { http, url, known: RwLock::default(), refreshing: Mutex::default() }
    }

    pub async fn find(&self, key_id: &str) -> Result<Jwk, RequestError> {
        for max_age in [LIFETIME, REFRESH_INTERVAL] {
            if let Some(key) = self.get(max_age).await?.find(key_id) {
                return Ok(key.clone());
            }
        }

        Err(RequestError::Unauthenticated)
    }

    async fn get(&self, max_age: Duration) -> Result<Arc<JwkSet>, RequestError> {
        if let Some(keys) = self.younger_than(max_age) {
            return Ok(keys);
        }

        let _refreshing = self.refreshing.lock().await;

        if let Some(keys) = self.younger_than(max_age) {
            return Ok(keys);
        }

        if self.failed_recently() {
            return Err(RequestError::KeysUnavailable);
        }

        let fetched = self.fetch().await.map(Arc::new);
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);

        match &fetched {
            Some(keys) => *known = Known { keys: Some((keys.clone(), Instant::now())), failed_at: None },
            None => known.failed_at = Some(Instant::now()),
        }

        fetched.ok_or(RequestError::KeysUnavailable)
    }

    fn younger_than(&self, max_age: Duration) -> Option<Arc<JwkSet>> {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        let (keys, fetched_at) = known.keys.as_ref()?;
        (fetched_at.elapsed() < max_age).then(|| keys.clone())
    }

    fn failed_recently(&self) -> bool {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.failed_at.is_some_and(|failed_at| failed_at.elapsed() < RETRY_INTERVAL)
    }

    async fn fetch(&self) -> Option<JwkSet> {
        let mut response = self.http.get(&self.url).send().await.ok()?;

        if response.status() != StatusCode::OK {
            return None;
        }

        let mut document = Vec::new();

        while let Some(chunk) = response.chunk().await.ok()? {
            if document.len() + chunk.len() > DOCUMENT_LIMIT {
                return None;
            }

            document.extend_from_slice(&chunk);
        }

        let keys: JwkSet = serde_json::from_slice(&document).ok()?;
        keys.keys.iter().any(|key| DecodingKey::from_jwk(key).is_ok()).then_some(keys)
    }
}
