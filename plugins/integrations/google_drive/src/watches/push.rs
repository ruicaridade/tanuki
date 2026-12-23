use tanuki::models::Connection;
use tanuki::prelude::*;

use crate::errors::WatchError;
use crate::events::{ChangeKind, GoogleDriveSyncCompleted};
use crate::google::Google;
use crate::google::watches::{Watch, WatchCreate};
use crate::models::Watcher;
use crate::queries;
use crate::schema::GoogleDriveNotifications;
use crate::watches::target::Target;
use crate::watches::{Targets, WatchService, find_file, is_survivable};

impl WatchService {
    pub(super) async fn renew_watches(
        &self,
        connection: &Connection,
        notifications: &GoogleDriveNotifications,
        targets: Targets,
    ) -> Result {
        queries::delete_snapshots(&self.db, connection.id, &[]).await?;

        if queries::exists_shared_topic(&self.db, connection.id, notifications).await? {
            return Err(WatchError::SharedTopic.into());
        }

        let google = self.open(connection)?;
        let mut watches = google.list_watches(&notifications.topic).await?;
        let mut failures = Vec::new();
        let mut active = 0;

        for (target, watchers) in targets {
            let watch = watches.remove(&*target.id);

            match renew_watch(&google, &notifications.topic, &target, &watchers, watch).await {
                Ok(watched) => active += usize::from(watched),
                Err(error) if is_survivable(&error) => failures.push(error),
                Err(error) => return Err(error),
            }
        }

        for unused in watches.values() {
            match google.delete_watch(unused).await {
                Err(error) if error.is_request() => failures.push(error.into()),
                answer => answer?,
            }
        }

        let count = failures.len();

        if let Some(first) = failures.into_iter().next() {
            return Err(WatchError::Sync { count, first }.into());
        }

        self.events.emit(GoogleDriveSyncCompleted { connection_id: connection.id, targets: active }).await?;
        Ok(())
    }
}

async fn renew_watch(
    google: &Google,
    topic: &str,
    target: &Target,
    watchers: &[Watcher],
    watch: Option<Watch>,
) -> Result<bool> {
    let types = match find_file(google, &target.id).await? {
        Some(file) => visible_types(watchers, |watcher| watcher.sees(&file))?,
        None => Vec::new(),
    };

    match watch {
        Some(watch) if types.is_empty() => google.delete_watch(&watch).await?,
        Some(watch) if watch.covers_children() != target.folder => return Err(WatchError::Descendants.into()),
        Some(watch) => google.update_watch(&watch, &types).await?,
        None if types.is_empty() => {}
        None => {
            let watch = WatchCreate { topic, file_id: &target.id, types: &types, folder: target.folder };
            google.create_watch(watch).await?;
        }
    }

    Ok(!types.is_empty())
}

fn visible_types(watchers: &[Watcher], sees: impl Fn(&Watcher) -> Result<bool>) -> Result<Vec<&'static str>> {
    let mut types = Vec::new();

    for watcher in watchers {
        if sees(watcher)? {
            types.extend(ChangeKind::of_event(&watcher.event_type).map(|kind| kind.workspace));
        }
    }

    types.sort_unstable();
    types.dedup();
    Ok(types)
}
