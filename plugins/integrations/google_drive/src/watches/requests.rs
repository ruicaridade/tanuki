use sqlx::PgPool;
use tanuki_plugin::Core;
use tanuki_plugin::protocol::{PluginEvent, PluginOccurrence};
use uuid::Uuid;

use crate::errors::Result;
use crate::events::{GoogleDriveSyncRequested, POLLED, SYNC_REQUESTED, keyed};
use crate::queries;
use crate::watches::connections;

pub struct SyncRequester<'a> {
    pub db: &'a PgPool,
    pub core: &'a Core,
    pub cause: &'a PluginOccurrence,
}

impl SyncRequester<'_> {
    pub async fn renew(&self) -> Result<Vec<PluginEvent>> {
        let connections = connections::list_pushed_connection_ids(self.core).await?;
        self.request(connections)
    }

    pub async fn poll(&self) -> Result<Vec<PluginEvent>> {
        let mut polled = connections::list_polled_connection_ids(self.core, &POLLED).await?;
        polled.extend(queries::list_snapshot_connection_ids(self.db).await?);
        self.request(polled)
    }

    pub async fn request_for(&self, bot_id: Uuid) -> Result<Vec<PluginEvent>> {
        let connection = self.core.bot_connection(bot_id).await?;
        self.request(connection.map(|held| held.id))
    }

    pub fn request(&self, connections: impl IntoIterator<Item = Uuid>) -> Result<Vec<PluginEvent>> {
        let requests = connections.into_iter().map(|connection_id| {
            let key = format!("google_drive.sync:{}:{connection_id}", self.cause.id);
            Ok(keyed(SYNC_REQUESTED, key, &GoogleDriveSyncRequested { connection_id })?)
        });
        requests.collect()
    }
}
