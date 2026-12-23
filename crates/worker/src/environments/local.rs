use std::sync::Arc;

use async_trait::async_trait;
use tanuki_protocol::{EnvironmentKind, HarnessResult};

use crate::channel::Channel;
use crate::environments::Environment;
use crate::error::{Result, WorkerError};
use crate::harnesses::{Harness, run_monitored};
use crate::settings::{SettingsError, WorkerSettings};

pub struct LocalRuntime {
    harness: Arc<dyn Harness>,
}

impl LocalRuntime {
    pub fn new(harness: impl Harness + 'static) -> Self {
        Self {
            harness: Arc::new(harness),
        }
    }
}

#[async_trait]
impl Environment for LocalRuntime {
    fn validate(&self, settings: &WorkerSettings) -> Result<(), SettingsError> {
        if settings.placement.environment != EnvironmentKind::Local || settings.harness != self.harness.kind()
        {
            return Err(SettingsError::Registration("local harness"));
        }
        if !self.harness.supports(settings.placement) {
            return Err(SettingsError::Registration("local workspace"));
        }

        Ok(())
    }

    async fn execute(&self, channel: &Channel) -> Result<HarnessResult> {
        if channel.assignment().placement.environment != EnvironmentKind::Local {
            return Err(WorkerError::Mismatch("local environment"));
        }

        run_monitored(self.harness.as_ref(), channel).await
    }
}
