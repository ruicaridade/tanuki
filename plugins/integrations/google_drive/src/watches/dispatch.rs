use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use tanuki_plugin::protocol::{PluginEvent, PluginOccurrence};
use uuid::Uuid;

use crate::errors::Result;
use crate::events::{
    COMMENT_CREATED, Change, ChangeKind, FILE_CREATED, FILE_MODIFIED, GoogleDriveNotificationReceived,
    comment_key, document_key, keyed, read, update_key, upload_key,
};
use crate::google::files::File;
use crate::models::Watcher;
use crate::schema::Connection;
use crate::watches::target::Target;
use crate::watches::{WatchService, connections, find_file};

impl WatchService<'_> {
    pub async fn dispatch(&self, event: &PluginOccurrence) -> Result<Option<PluginEvent>> {
        let notification: GoogleDriveNotificationReceived = read(event)?;
        let connection_id = notification.connection_id;
        let (Some(held), Some(kind)) = (
            connections::find_connection(self.core, connection_id).await?,
            ChangeKind::of_workspace(&notification.change),
        ) else {
            return Ok(None);
        };
        let connection = Connection::read(held)?;
        let is_current = connection.updated_at()? <= event.occurred_at
            && connection.settings.notifications.is_none() == notification.polled_subscriptions.is_some();

        if !is_current {
            return Ok(None);
        }

        let watchers = connections::list_watchers(self.core, connection_id, &[kind.event]).await?;

        if watchers.is_empty() {
            return Ok(None);
        }

        let file = find_file(&self.clients.open(connection), &notification.file_id).await?;
        let Some(file) = file.filter(|file| !file.trashed) else {
            return Ok(None);
        };
        let author = self.find_author(&notification, kind, &file).await?;
        let told = watchers.iter().filter(|watcher| {
            Some(watcher.bot_id) != author && is_told(watcher, &notification, event.occurred_at, &file)
        });
        let told: BTreeSet<Uuid> = told.map(|watcher| watcher.subscription_id).collect();

        if told.is_empty() {
            return Ok(None);
        }

        let change = Change::new(notification, file);
        Ok(Some(PluginEvent {
            occurred_at: Some(event.occurred_at),
            conversation: Some(change.conversation()),
            subscription_ids: Some(told),
            ..keyed(kind.event, format!("{}:{}", kind.event, event.id), &change)?
        }))
    }

    async fn find_author(
        &self,
        notification: &GoogleDriveNotificationReceived,
        kind: &ChangeKind,
        file: &File,
    ) -> Result<Option<Uuid>> {
        let connection_id = notification.connection_id;
        let keys = match kind.event {
            FILE_CREATED => vec![upload_key(connection_id, &file.id), document_key(connection_id, &file.id)],
            FILE_MODIFIED => {
                let version = file.version.iter();
                version.map(|version| update_key(connection_id, &file.id, version)).collect()
            }
            COMMENT_CREATED => {
                let comment = notification.comment_id.iter();
                comment.map(|comment| comment_key(connection_id, &file.id, comment)).collect()
            }
            _ => Vec::new(),
        };

        for key in keys {
            if let Some(written) = self.core.find_event(&key).await? {
                return Ok(author(&written));
            }
        }

        Ok(None)
    }
}

pub fn author(written: &PluginOccurrence) -> Option<Uuid> {
    written.data.get("bot_id")?.as_str()?.parse().ok()
}

fn is_told(
    watcher: &Watcher,
    notification: &GoogleDriveNotificationReceived,
    occurred_at: DateTime<Utc>,
    file: &File,
) -> bool {
    let polled = notification.polled_subscriptions.as_ref();
    let subscribed = polled.is_none_or(|subscriptions| subscriptions.contains(&watcher.subscription_id));
    let was_watching = watcher.created_at.max(watcher.assigned_at) <= occurred_at;
    let covered = Target::of(&watcher.filter).is_some_and(|target| target.covers(file));

    subscribed && was_watching && covered && watcher.sees(file)
}
