use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::parse;

use crate::events::{
    Change, ChangeKind, GoogleDocCreated, GoogleDriveCommentAdded, GoogleDriveCommentCreated,
    GoogleDriveFileCreated, GoogleDriveFileModified, GoogleDriveFileUpdated, GoogleDriveFileUploaded,
    GoogleDriveNotificationReceived,
};
use crate::google::files::File;
use crate::models::Watcher;
use crate::queries;
use crate::schema::GoogleDriveSettings;
use crate::watches::target::Target;
use crate::watches::{WatchService, find_file};

impl WatchService {
    pub async fn dispatch(&self, notification: &On<GoogleDriveNotificationReceived>) -> Result {
        let connection_id = notification.connection_id;
        let (Some(connection), Some(kind)) = (
            queries::find_connection(&self.db, connection_id).await?,
            ChangeKind::of_workspace(&notification.change),
        ) else {
            return Ok(());
        };
        let settings: GoogleDriveSettings = parse(connection.settings.0.clone().into())?;
        let is_current = connection.updated_at <= notification.occurred_at()
            && settings.notifications.is_none() == notification.polled_subscriptions.is_some();

        if !is_current {
            return Ok(());
        }

        let watchers = queries::list_watchers(&self.db, connection_id, &[kind.event], utc_now()).await?;

        if watchers.is_empty() {
            return Ok(());
        }

        let file = find_file(&self.open(&connection)?, &notification.file_id).await?;
        let Some(file) = file.filter(|file| !file.trashed) else {
            return Ok(());
        };
        let author = self.find_author(notification, kind, &file).await?;
        let mut told = Vec::new();

        for watcher in watchers {
            if Some(watcher.bot_id) != author && is_told(&watcher, notification, &file)? {
                told.push(watcher.subscription_id);
            }
        }

        if told.is_empty() {
            return Ok(());
        }

        let mut change = (kind.report)(Change::new(notification, file));
        change.envelope.key = Some(format!("{}:{}", kind.event, notification.id()));
        change.envelope.occurred_at = notification.occurred_at();
        change.envelope.subscriptions = Some(told.into_iter().collect());

        self.events.emit(change).await?;
        Ok(())
    }

    async fn find_author(
        &self,
        notification: &GoogleDriveNotificationReceived,
        kind: &ChangeKind,
        file: &File,
    ) -> Result<Option<Uuid>> {
        let connection_id = notification.connection_id;
        let keys = match kind.event {
            GoogleDriveFileCreated::NAME => vec![
                GoogleDriveFileUploaded::key(connection_id, &file.id),
                GoogleDocCreated::key(connection_id, &file.id),
            ],
            GoogleDriveFileModified::NAME => {
                let version = file.version.iter();
                version.map(|version| GoogleDriveFileUpdated::key(connection_id, &file.id, version)).collect()
            }
            GoogleDriveCommentCreated::NAME => {
                let comment = notification.comment_id.iter();
                comment
                    .map(|comment| GoogleDriveCommentAdded::key(connection_id, &file.id, comment))
                    .collect()
            }
            _ => Vec::new(),
        };

        for key in keys {
            if let Some(written) = self.events.log().find(&self.db, &key).await? {
                return Ok(written.acting_bot());
            }
        }

        Ok(None)
    }
}

fn is_told(
    watcher: &Watcher,
    notification: &On<GoogleDriveNotificationReceived>,
    file: &File,
) -> Result<bool> {
    let polled = notification.polled_subscriptions.as_ref();
    let subscribed = polled.is_none_or(|subscriptions| subscriptions.contains(&watcher.subscription_id));
    let was_watching = watcher.created_at.max(watcher.assigned_at) <= notification.occurred_at();
    let covered = Target::of(&watcher.filter).is_some_and(|target| target.covers(file));

    Ok(subscribed && was_watching && covered && watcher.sees(file)?)
}
