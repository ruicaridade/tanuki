use std::sync::Arc;

use tanuki_provider::{LinkedProvider, Provider};

use crate::error::Result;
use crate::settings::{SettingsError, WorkerSettings};

pub async fn select(settings: &WorkerSettings) -> Result<Arc<dyn Provider>> {
    Ok(linked(settings.provider.as_deref())?.connect().await?)
}

fn linked(chosen: Option<&str>) -> Result<&'static LinkedProvider, SettingsError> {
    LinkedProvider::all().find(|provider| Some(provider.name) == chosen).ok_or_else(|| {
        let names: Vec<_> = LinkedProvider::all().map(|provider| provider.name).collect();
        SettingsError::Provider(if names.is_empty() { "none".to_owned() } else { names.join(", ") })
    })
}
