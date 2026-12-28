use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::errors::{Error, Result, WatchError};
use crate::events::{ChangeKind, GoogleDriveSyncCompleted, SYNC_COMPLETED, keyed};
use crate::google::Google;
use crate::google::files::File;
use crate::google::watches::{Watch, WatchCreate};
use crate::models::Watcher;
use crate::schema::{Connection, GoogleDriveNotifications};
use crate::watches::target::Target;
use crate::watches::{Targets, WatchService, connections, find_file};

impl WatchService<'_> {
    pub(super) async fn renew_watches(
        &self,
        connection: Connection,
        notifications: &GoogleDriveNotifications,
        targets: Targets,
        operation_id: Uuid,
    ) -> Result<Vec<PluginEvent>> {
        let connection_id = connection.id;
        self.forget(connection_id).await?;

        if connections::exists_shared_topic(self.core, connection_id, notifications).await? {
            return Err(WatchError::SharedTopic.into());
        }

        let google = self.clients.open(connection);
        let mut watches = google.list_watches(&notifications.topic).await?;
        let mut failures = Vec::new();
        let mut active = 0;

        for (target, watchers) in targets {
            let watch = watches.remove(&*target.id);

            match renew_watch(&google, &notifications.topic, &target, &watchers, watch).await {
                Ok(watched) => active += usize::from(watched),
                Err(error) if error.is_survivable() => failures.push(error),
                Err(error) => return Err(error),
            }
        }

        for unused in watches.values() {
            match google.delete_watch(unused).await {
                Err(error) if error.is_request() => failures.push(Error::from(error)),
                answer => answer?,
            }
        }

        let count = failures.len();

        if let Some(first) = failures.into_iter().next() {
            return Err(WatchError::Sync { count, first: Box::new(first) }.into());
        }

        let completed = GoogleDriveSyncCompleted { connection_id, targets: active };
        Ok(vec![keyed(SYNC_COMPLETED, format!("{SYNC_COMPLETED}:{operation_id}"), &completed)?])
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
        Some(file) => visible_types(watchers, &file),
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

fn visible_types(watchers: &[Watcher], file: &File) -> Vec<&'static str> {
    let visible = watchers.iter().filter(|watcher| watcher.sees(file));
    let kinds = visible.filter_map(|watcher| ChangeKind::of_event(&watcher.event_type));
    let mut types: Vec<&str> = kinds.map(|kind| kind.workspace).collect();

    types.sort_unstable();
    types.dedup();
    types
}
