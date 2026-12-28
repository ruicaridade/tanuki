use std::sync::Arc;

use backon::{ExponentialBuilder, Retryable};
use sqlx::PgPool;
use tanuki_plugin::Core;
use tokio::sync::OnceCell;

use crate::api::SlackApi;
use crate::errors::{Failure, Result, SlackError};

pub const EVENTS_PATH: &str = "/events/slack";
pub const CALLBACK_PATH: &str = "/plugins/slack/oauth/callback";
const MISSING_KEY: &str = "TANUKI_SECRET_KEY is not set";

pub struct Desk {
    pub api: Arc<SlackApi>,
    pub db: PgPool,
    pub core: Core,
    configured: OnceCell<bool>,
}

impl Desk {
    pub fn new(api: Arc<SlackApi>, db: PgPool, core: Core) -> Self {
        Self { api, db, core, configured: OnceCell::new() }
    }

    pub fn url(&self, path: &str) -> Result<String> {
        match self.core.public_url().trim_end_matches('/') {
            "" => Err(SlackError::NotConfigured.into()),
            public => Ok(format!("{public}{path}")),
        }
    }

    pub async fn configured(&self) -> Result<bool> {
        self.configured.get_or_try_init(|| self.check_setup()).await.copied()
    }

    pub async fn require(&self) -> Result {
        if self.configured().await? { Ok(()) } else { Err(SlackError::NotConfigured.into()) }
    }

    pub async fn seal(&self, value: &str) -> Result<String> {
        let sealed = (|| self.core.seal(value)).retry(ExponentialBuilder::default().with_jitter()).await;
        sealed.map_err(Failure::Core)
    }

    pub async fn open(&self, sealed: &str) -> Result<String> {
        Ok(self.core.open(sealed).await?)
    }

    pub async fn try_open(&self, sealed: &str) -> Result<Option<String>> {
        match self.core.open(sealed).await {
            Err(refusal) if refusal.0.permanent => Ok(None),
            opened => Ok(Some(opened?)),
        }
    }

    async fn check_setup(&self) -> Result<bool> {
        if self.core.public_url().is_empty() {
            return Ok(false);
        }

        match self.core.seal(EVENTS_PATH).await {
            Err(refusal) if refusal.to_string().contains(MISSING_KEY) => Ok(false),
            sealed => Ok(sealed.map(|_| true)?),
        }
    }
}
