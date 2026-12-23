use tanuki::prelude::*;

use crate::schema::GoogleDriveWatchListItem;
use crate::watches::WatchService;

pub struct WatchTool {
    watches: Dep<WatchService>,
}

#[tools("google_drive", read_only)]
impl WatchTool {
    pub fn new(watches: Dep<WatchService>) -> Self {
        Self { watches }
    }

    #[tool(
        "Check which Drive subscriptions are active and when push subscriptions expire. \
        Polling starts after the first successful scan. STALE means recent scans have not succeeded."
    )]
    async fn list_google_drive_watches(
        &self,
        context: &ToolContext,
    ) -> Result<Vec<GoogleDriveWatchListItem>> {
        self.watches.status(&context.bot).await
    }
}
