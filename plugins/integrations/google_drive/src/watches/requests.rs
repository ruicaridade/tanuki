use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::connection as connections;

use crate::events::{GoogleDriveSyncRequested, POLLED};
use crate::{NAME, queries};

pub type SyncRequests = Dep<SyncRequester>;

#[derive(Service)]
pub struct SyncRequester {
    db: Db,
    events: EventSink,
}

impl SyncRequester {
    pub async fn renew(&self) -> Result {
        for connection_id in queries::list_pushed_connection_ids(&self.db).await? {
            self.request(connection_id).await?;
        }

        Ok(())
    }

    pub async fn poll(&self) -> Result {
        for connection_id in queries::list_polled_connection_ids(&self.db, &POLLED, utc_now()).await? {
            self.request(connection_id).await?;
        }

        Ok(())
    }

    pub async fn request_for(&self, bot_id: Uuid) -> Result {
        match connections::find_bot_connection(&self.db, bot_id, NAME).await? {
            Some(assigned) => self.request(assigned.connection_id).await,
            None => Ok(()),
        }
    }

    pub async fn request(&self, connection_id: Uuid) -> Result {
        let cause = self.events.cause().map(|event| event.id()).unwrap_or_default();
        let request = GoogleDriveSyncRequested { connection_id };

        self.events.emit(request.draft().keyed(format!("google_drive.sync:{cause}:{connection_id}"))).await?;
        Ok(())
    }
}
