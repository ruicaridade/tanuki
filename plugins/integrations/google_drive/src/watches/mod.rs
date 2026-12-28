pub mod connections;
mod dispatch;
mod polling;
mod push;
mod requests;
mod status;
mod target;

use indexmap::IndexMap;
use reqwest::StatusCode;
use sqlx::PgPool;
use tanuki_plugin::Core;
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::errors::{GoogleError, Result};
use crate::events::{CHANGES, POLLED};
use crate::google::files::File;
use crate::google::{Google, GoogleClients};
use crate::models::Watcher;
use crate::queries;
use crate::schema::{Connection, GoogleDriveBotSettings};
use crate::watches::target::Target;

pub use dispatch::author;
pub use requests::SyncRequester;
pub use status::{compose, refuses};

type Targets = IndexMap<Target, Vec<Watcher>>;

pub struct WatchService<'a> {
    pub db: &'a PgPool,
    pub core: &'a Core,
    pub clients: &'a GoogleClients,
}

impl WatchService<'_> {
    pub async fn synchronize(&self, connection_id: Uuid, operation_id: Uuid) -> Result<Vec<PluginEvent>> {
        let Some(held) = connections::find_connection(self.core, connection_id).await? else {
            self.forget(connection_id).await?;
            return Ok(Vec::new());
        };
        let connection = Connection::read(held)?;

        match connection.settings.notifications.clone() {
            Some(notifications) => {
                let targets = self.targets(connection_id, &watched_events()).await?;
                self.renew_watches(connection, &notifications, targets, operation_id).await
            }
            None => {
                let targets = self.targets(connection_id, &POLLED).await?;
                self.poll(connection, targets, operation_id).await
            }
        }
    }

    async fn forget(&self, connection_id: Uuid) -> Result {
        queries::delete_snapshots(self.db, connection_id, &[]).await?;
        queries::delete_report(self.db, connection_id).await?;
        Ok(())
    }

    async fn targets(&self, connection_id: Uuid, event_types: &[&str]) -> Result<Targets> {
        let mut targets = Targets::new();

        for watcher in connections::list_watchers(self.core, connection_id, event_types).await? {
            if let Some(target) = Target::of(&watcher.filter) {
                targets.entry(target).or_default().push(watcher);
            }
        }

        Ok(targets)
    }
}

impl Watcher {
    fn sees(&self, file: &File) -> bool {
        sees(&self.bot_settings, file)
    }
}

fn sees(settings: &GoogleDriveBotSettings, file: &File) -> bool {
    !file.trashed && settings.allows(file.drive_id.as_deref())
}

fn watched_events() -> Vec<&'static str> {
    CHANGES.iter().map(|kind| kind.event).collect()
}

async fn find_file(google: &Google, file_id: &str) -> Result<Option<File>, GoogleError> {
    match google.get_file(file_id).await {
        Err(error) if error.status_code() == Some(StatusCode::NOT_FOUND) => Ok(None),
        answer => answer.map(Some),
    }
}
