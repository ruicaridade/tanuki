use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use tanuki_plugin::Refusal;
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::clock::utc_now;
use crate::errors::{Error, Result, WatchError};
use crate::events::{
    ChangeKind, FILE_CREATED, FILE_MODIFIED, FILE_MOVED, FILE_RENAMED, GoogleDriveNotificationReceived,
    GoogleDrivePollFailed, NOTIFICATION_RECEIVED, POLL_FAILED, keyed,
};
use crate::google::Google;
use crate::google::files::{File, Listing};
use crate::models::{FileState, FileStates, Report, Snapshot, Watcher};
use crate::queries;
use crate::schema::Connection;
use crate::watches::target::Target;
use crate::watches::{Targets, WatchService, find_file};

const PAGE_SIZE: usize = 1000;

#[derive(PartialEq, Eq, Hash)]
struct Detected {
    event: &'static str,
    file_id: String,
    version: String,
}

#[derive(Default)]
struct Scan {
    watchers: Vec<Watcher>,
    files: Vec<File>,
}

#[derive(Default)]
struct Poll {
    snapshots: Vec<Snapshot>,
    keep: Vec<String>,
    events: Vec<PluginEvent>,
}

impl WatchService<'_> {
    pub(super) async fn poll(
        &self,
        connection: Connection,
        targets: Targets,
        operation_id: Uuid,
    ) -> Result<Vec<PluginEvent>> {
        let connection_id = connection.id;
        let report = queries::find_report(self.db, connection_id).await?;
        let previous = report.as_ref().map(|report| report.operation_id);

        let lost = match report {
            Some(report) if report.operation_id == operation_id => return Ok(report.events.0),
            Some(report) => self.list_lost(report).await?,
            None => Vec::new(),
        };

        let poll = self.detect(connection, targets, operation_id).await?;
        self.save(connection_id, previous, operation_id, lost, poll).await
    }

    async fn list_lost(&self, report: Report) -> Result<Vec<PluginEvent>> {
        let Some(key) = report.events.last().and_then(|event| event.key.as_deref()) else {
            return Ok(Vec::new());
        };
        let arrived = self.core.find_event(key).await?.is_some();

        Ok(if arrived { Vec::new() } else { report.events.0 })
    }

    async fn save(
        &self,
        connection_id: Uuid,
        previous: Option<Uuid>,
        operation_id: Uuid,
        mut events: Vec<PluginEvent>,
        poll: Poll,
    ) -> Result<Vec<PluginEvent>> {
        events.extend(poll.events);
        let report = Report { operation_id, events: Json(events) };
        let mut transaction = self.db.begin().await?;

        if !queries::update_report(&mut *transaction, connection_id, previous, &report).await? {
            return Err(Refusal::new("another scan of this connection finished first").into());
        }

        for snapshot in poll.snapshots {
            queries::update_snapshot(&mut *transaction, connection_id, snapshot).await?;
        }

        queries::delete_snapshots(&mut *transaction, connection_id, &poll.keep).await?;
        transaction.commit().await?;
        Ok(report.events.0)
    }

    async fn detect(&self, connection: Connection, targets: Targets, operation_id: Uuid) -> Result<Poll> {
        let (connection_id, updated_at) = (connection.id, connection.updated_at()?);
        let snapshots = queries::list_snapshots(self.db, connection_id).await?;
        let mut snapshots: HashMap<String, Snapshot> =
            snapshots.into_iter().map(|snapshot| (snapshot.target_id.clone(), snapshot)).collect();
        let mut detected: IndexMap<Detected, BTreeSet<Uuid>> = IndexMap::new();
        let mut poll = Poll::default();
        let google = self.clients.open(connection);

        for (target, watchers) in targets {
            let checked_at = utc_now();
            let target_id = target.id.to_string();

            let scan = match scan(&google, &target, watchers).await {
                Ok(scan) => scan,
                Err(error) if error.is_survivable() => {
                    poll.events.push(failure(connection_id, &target_id, &error, operation_id)?);
                    poll.keep.push(target_id);
                    continue;
                }
                Err(error) => return Err(error),
            };

            if scan.watchers.is_empty() {
                continue;
            }

            let current = states(&scan.files);
            let previous = snapshots.remove(&target_id);

            if let Some(snapshot) = previous.filter(|found| found.checked_at >= updated_at) {
                for (event, file) in changes(&snapshot, &scan.files, &current) {
                    let watching = watching(&scan.watchers, &snapshot, event, file);

                    if !watching.is_empty() {
                        let version =
                            file.version.clone().unwrap_or_else(|| snapshot.checked_at.to_rfc3339());
                        let change = Detected { event, file_id: file.id.clone(), version };
                        detected.entry(change).or_default().extend(watching);
                    }
                }
            }

            let subscription_ids = scan.watchers.iter().map(|watcher| watcher.subscription_id).collect();
            poll.keep.push(target_id.clone());
            poll.snapshots.push(Snapshot { target_id, checked_at, subscription_ids, files: Json(current) });
        }

        let found_at = utc_now();

        for (change, subscriptions) in detected {
            poll.events.extend(notification(connection_id, change, subscriptions, found_at)?);
        }

        Ok(poll)
    }
}

fn failure(connection_id: Uuid, target_id: &str, error: &Error, operation_id: Uuid) -> Result<PluginEvent> {
    let failed = GoogleDrivePollFailed {
        connection_id,
        target_id: target_id.to_owned(),
        status_code: error.status_code().map(|status| status.as_u16()),
    };
    let failed = keyed(POLL_FAILED, format!("{POLL_FAILED}:{operation_id}:{target_id}"), &failed)?;
    Ok(PluginEvent { occurred_at: Some(utc_now()), ..failed })
}

fn notification(
    connection_id: Uuid,
    change: Detected,
    subscriptions: BTreeSet<Uuid>,
    found_at: DateTime<Utc>,
) -> Result<Option<PluginEvent>> {
    let Some(kind) = ChangeKind::of_event(change.event) else {
        return Ok(None);
    };
    let Detected { event, file_id, version } = change;
    let digest = hex::encode(Sha256::digest(format!("{connection_id}:{event}:{file_id}:{version}")));
    let received = GoogleDriveNotificationReceived {
        connection_id,
        change: kind.workspace.to_owned(),
        file_id,
        polled_subscriptions: Some(subscriptions),
        resource_id: None,
        comment_id: None,
    };

    let received = keyed(NOTIFICATION_RECEIVED, format!("google_drive.poll:{digest}"), &received)?;
    Ok(Some(PluginEvent { occurred_at: Some(found_at), ..received }))
}

async fn scan(google: &Google, target: &Target, watchers: Vec<Watcher>) -> Result<Scan> {
    let found = find_file(google, &target.id).await?;
    let Some(file) = found.filter(|file| file.id == *target.id && target.misfit(file).is_none()) else {
        return Ok(Scan::default());
    };
    let allowed: Vec<Watcher> = watchers.into_iter().filter(|watcher| watcher.sees(&file)).collect();

    let files = match (allowed.is_empty(), target.folder) {
        (true, _) => Vec::new(),
        (false, true) => list_children(google, &file).await?,
        (false, false) => vec![file],
    };
    Ok(Scan { watchers: allowed, files })
}

async fn list_children(google: &Google, folder: &File) -> Result<Vec<File>> {
    let query = format!("'{}' in parents and trashed = false", folder.id);
    let listing =
        Listing { query: &query, drive: folder.drive_id.as_deref(), order_by: None, page_size: PAGE_SIZE };
    let mut files = IndexMap::new();
    let mut seen = HashSet::new();
    let mut next: Option<String> = None;

    loop {
        let page = google.file_page(&listing, next.as_deref()).await?;

        if page.incomplete_search {
            return Err(WatchError::IncompleteListing.into());
        }

        let children =
            page.files.into_iter().filter(|file| file.parents.contains(&folder.id) && !file.trashed);
        files.extend(children.map(|file| (file.id.clone(), file)));
        next = page.next_page_token;

        match &next {
            None => return Ok(files.into_values().collect()),
            Some(token) if !seen.insert(token.clone()) => return Err(WatchError::RepeatedPage.into()),
            Some(_) => {}
        }
    }
}

fn states(files: &[File]) -> FileStates {
    let states = files.iter().map(|file| {
        let state = FileState {
            parent: file.folder().map(str::to_owned),
            name_hash: hex::encode(Sha256::digest(&file.name)),
            modified: file.modified_time,
        };
        (file.id.clone(), state)
    });
    states.collect()
}

fn changes<'a>(
    snapshot: &Snapshot,
    files: &'a [File],
    current: &FileStates,
) -> Vec<(&'static str, &'a File)> {
    let mut changes = Vec::new();

    for file in files {
        let after = &current[&file.id];

        let Some(before) = snapshot.files.get(&file.id) else {
            let is_new = file.created_time.is_some_and(|created| created >= snapshot.checked_at);
            changes.push((if is_new { FILE_CREATED } else { FILE_MOVED }, file));
            continue;
        };
        let moved = before.parent != after.parent;
        let renamed = before.name_hash != after.name_hash;

        if moved {
            changes.push((FILE_MOVED, file));
        }

        if renamed {
            changes.push((FILE_RENAMED, file));
        }

        if !moved && !renamed && before.modified != after.modified {
            changes.push((FILE_MODIFIED, file));
        }
    }

    changes
}

fn watching(watchers: &[Watcher], snapshot: &Snapshot, event: &str, file: &File) -> Vec<Uuid> {
    let watching = watchers.iter().filter(|watcher| {
        let known = snapshot.subscription_ids.contains(&watcher.subscription_id)
            && watcher.assigned_at <= snapshot.checked_at;

        known && watcher.event_type == event && watcher.sees(file)
    });
    watching.map(|watcher| watcher.subscription_id).collect()
}
