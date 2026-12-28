use std::sync::Arc;

use backon::{ExponentialBuilder, Retryable};
use sqlx::PgPool;
use tanuki_plugin::Core;
use tokio::sync::{Notify, OnceCell};

use crate::api::SlackApi;
use crate::errors::{Failure, Result, SlackError};

const PROBE: &str = "probe";
const DASHBOARD_PATH: &str = "/plugins/dashboard/#/connections/slack/";
const MISSING_KEY: &str = "TANUKI_SECRET_KEY is not set";

#[derive(Default)]
pub struct Signals {
    pub apps: Notify,
    pub inbox: Notify,
}

pub struct Desk {
    pub api: Arc<SlackApi>,
    pub db: PgPool,
    pub core: Core,
    pub signals: Arc<Signals>,
    configured: OnceCell<bool>,
}

impl Desk {
    pub fn new(api: Arc<SlackApi>, db: PgPool, core: Core, signals: Arc<Signals>) -> Self {
        Self { api, db, core, signals, configured: OnceCell::new() }
    }

    pub fn dashboard_url(&self, team_id: &str) -> Option<String> {
        let public = self.core.public_url().trim_end_matches('/');
        (!public.is_empty()).then(|| format!("{public}{DASHBOARD_PATH}{team_id}"))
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

    async fn check_setup(&self) -> Result<bool> {
        match self.core.seal(PROBE).await {
            Err(refusal) if refusal.to_string().contains(MISSING_KEY) => Ok(false),
            sealed => Ok(sealed.map(|_| true)?),
        }
    }
}
