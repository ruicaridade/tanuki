mod dispatch;
mod polling;
mod push;
mod requests;
mod status;
mod target;

use indexmap::IndexMap;
use reqwest::StatusCode;
use tanuki::clock::utc_now;
use tanuki::models::Connection;
use tanuki::prelude::*;
use tanuki::schema::{JsonObject, parse};
use tanuki::secrets::SecretSeal;

use crate::errors::{GoogleError, WatchError};
use crate::events::{CHANGES, POLLED};
use crate::google::files::File;
use crate::google::{Google, GoogleClients};
use crate::models::Watcher;
use crate::queries;
use crate::schema::{GoogleDriveBotSettings, GoogleDriveSettings};
use crate::watches::target::Target;

pub use requests::SyncRequests;

type Targets = IndexMap<Target, Vec<Watcher>>;

#[derive(Service)]
pub struct WatchService {
    db: Db,
    events: EventSink,
    clients: Dep<GoogleClients>,
    context: Dep<Context>,
}

impl WatchService {
    pub async fn synchronize(&self, connection_id: Uuid) -> Result {
        let Some(connection) = queries::find_connection(&self.db, connection_id).await? else {
            return queries::delete_snapshots(&self.db, connection_id, &[]).await;
        };
        let settings: GoogleDriveSettings = parse(connection.settings.0.clone().into())?;

        match settings.notifications {
            Some(notifications) => {
                let targets = self.targets(connection_id, &watched_events()).await?;
                self.renew_watches(&connection, &notifications, targets).await
            }
            None => {
                let targets = self.targets(connection_id, &POLLED).await?;
                self.poll(&connection, targets).await
            }
        }
    }

    async fn targets(&self, connection_id: Uuid, event_types: &[&str]) -> Result<Targets> {
        let mut targets = Targets::new();

        for watcher in queries::list_watchers(&self.db, connection_id, event_types, utc_now()).await? {
            if let Some(target) = Target::of(&watcher.filter) {
                targets.entry(target).or_default().push(watcher);
            }
        }

        Ok(targets)
    }

    fn open(&self, connection: &Connection) -> Result<Google> {
        self.open_google(connection.id, &connection.credential, &connection.settings)
    }

    fn open_google(&self, connection_id: Uuid, credential: &str, settings: &JsonObject) -> Result<Google> {
        let seal = SecretSeal::new(self.context.settings.secret_key.as_ref());
        let credential = parse(serde_json::from_str(&seal.open(credential)?)?)?;
        Ok(self.clients.open(connection_id, credential, &parse(settings.clone().into())?))
    }
}

impl Watcher {
    fn sees(&self, file: &File) -> Result<bool> {
        sees(&self.bot_settings, file)
    }
}

fn sees(bot_settings: &JsonObject, file: &File) -> Result<bool> {
    let settings: GoogleDriveBotSettings = parse(bot_settings.clone().into())?;
    Ok(!file.trashed && settings.allows(file.drive_id.as_deref()))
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

fn is_survivable(error: &Error) -> bool {
    error.is::<WatchError>() || error.find::<GoogleError>().is_some_and(GoogleError::is_request)
}
