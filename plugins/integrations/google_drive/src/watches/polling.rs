use std::collections::{BTreeSet, HashMap, HashSet};

use indexmap::IndexMap;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use tanuki::clock::utc_now;
use tanuki::models::Connection;
use tanuki::prelude::*;

use crate::errors::{GoogleError, WatchError};
use crate::events::{
    ChangeKind, GoogleDriveFileCreated, GoogleDriveFileModified, GoogleDriveFileMoved,
    GoogleDriveFileRenamed, GoogleDriveNotificationReceived, GoogleDrivePollFailed,
};
use crate::google::Google;
use crate::google::files::{File, Listing};
use crate::models::{FileState, FileStates, Snapshot, Watcher};
use crate::queries;
use crate::watches::target::Target;
use crate::watches::{Targets, WatchService, find_file, is_survivable};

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

impl WatchService {
    pub(super) async fn poll(&self, connection: &Connection, targets: Targets) -> Result {
        let snapshots = queries::list_snapshots(&self.db, connection.id).await?;
        let mut snapshots: HashMap<String, Snapshot> =
            snapshots.into_iter().map(|snapshot| (snapshot.target_id.clone(), snapshot)).collect();
        let mut detected: IndexMap<Detected, BTreeSet<Uuid>> = IndexMap::new();
        let mut keep = Vec::new();
        let google = if targets.is_empty() { None } else { Some(self.open(connection)?) };

        for (target, watchers) in targets {
            let Some(google) = &google else { break };
            let checked_at = utc_now();
            let target_id = target.id.to_string();

            let scan = match scan(google, &target, watchers).await {
                Ok(scan) => scan,
                Err(error) if is_survivable(&error) => {
                    self.report_failure(connection.id, &target_id, &error).await?;
                    keep.push(target_id);
                    continue;
                }
                Err(error) => return Err(error),
            };

            if scan.watchers.is_empty() {
                continue;
            }

            let current = states(&scan.files);
            let previous = snapshots.remove(&target_id);

            if let Some(snapshot) = previous.filter(|found| found.checked_at >= connection.updated_at) {
                for (event, file) in changes(&snapshot, &scan.files, &current) {
                    let watching = watching(&scan.watchers, &snapshot, event, file)?;

                    if !watching.is_empty() {
                        let version =
                            file.version.clone().unwrap_or_else(|| snapshot.checked_at.to_rfc3339());
                        let change = Detected { event, file_id: file.id.clone(), version };
                        detected.entry(change).or_default().extend(watching);
                    }
                }
            }

            let subscription_ids = scan.watchers.iter().map(|watcher| watcher.subscription_id).collect();
            let snapshot =
                Snapshot { target_id: target_id.clone(), checked_at, subscription_ids, files: Json(current) };
            queries::update_snapshot(&self.db, connection.id, snapshot).await?;
            keep.push(target_id);
        }

        queries::delete_snapshots(&self.db, connection.id, &keep).await?;

        for (change, subscriptions) in detected {
            self.report_change(connection.id, change, subscriptions).await?;
        }

        Ok(())
    }

    async fn report_failure(&self, connection_id: Uuid, target_id: &str, error: &Error) -> Result {
        let status = error.find::<GoogleError>().and_then(GoogleError::status_code);
        let failed = GoogleDrivePollFailed {
            connection_id,
            target_id: target_id.to_owned(),
            status_code: status.map(|status| status.as_u16()),
        };
        self.events.emit(failed).await?;
        Ok(())
    }

    async fn report_change(
        &self,
        connection_id: Uuid,
        change: Detected,
        subscriptions: BTreeSet<Uuid>,
    ) -> Result {
        let Some(kind) = ChangeKind::of_event(change.event) else {
            return Ok(());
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

        self.events.emit(received.draft().keyed(format!("google_drive.poll:{digest}"))).await?;
        Ok(())
    }
}

async fn scan(google: &Google, target: &Target, watchers: Vec<Watcher>) -> Result<Scan> {
    let found = find_file(google, &target.id).await?;
    let Some(file) = found.filter(|file| file.id == *target.id && target.misfit(file).is_none()) else {
        return Ok(Scan::default());
    };
    let mut allowed = Vec::new();

    for watcher in watchers {
        if watcher.sees(&file)? {
            allowed.push(watcher);
        }
    }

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
            changes
                .push((if is_new { GoogleDriveFileCreated::NAME } else { GoogleDriveFileMoved::NAME }, file));
            continue;
        };
        let moved = before.parent != after.parent;
        let renamed = before.name_hash != after.name_hash;

        if moved {
            changes.push((GoogleDriveFileMoved::NAME, file));
        }

        if renamed {
            changes.push((GoogleDriveFileRenamed::NAME, file));
        }

        if !moved && !renamed && before.modified != after.modified {
            changes.push((GoogleDriveFileModified::NAME, file));
        }
    }

    changes
}

fn watching(watchers: &[Watcher], snapshot: &Snapshot, event: &str, file: &File) -> Result<Vec<Uuid>> {
    let mut watching = Vec::new();

    for watcher in watchers {
        let known = snapshot.subscription_ids.contains(&watcher.subscription_id)
            && watcher.assigned_at <= snapshot.checked_at;

        if known && watcher.event_type == event && watcher.sees(file)? {
            watching.push(watcher.subscription_id);
        }
    }

    Ok(watching)
}
