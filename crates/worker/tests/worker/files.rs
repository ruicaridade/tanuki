use std::fs;
use std::os::unix::fs::symlink;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use tanuki_protocol::{FileOperation, FileRequest, Progress};
use tanuki_worker::files::{FileError, LocalFiles, WorkspaceFiles, share};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::fake_core::FakeCore;
use crate::fakes::assignment;

const PATIENCE: Duration = Duration::from_secs(5);

fn request(operation: FileOperation, path: &str, replace: bool) -> FileRequest {
    FileRequest {
        identifier: Uuid::now_v7(),
        operation,
        path: path.to_owned(),
        limit: 10,
        replace,
    }
}

async fn outcomes(core: &FakeCore, requests: Vec<FileRequest>) -> Vec<Option<String>> {
    let count = requests.len();
    core.records().requested_files.extend(requests);

    let finished = async {
        while core.records().file_outcomes.len() < count {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, finished).await.unwrap();

    let records = core.records();
    records
        .file_outcomes
        .iter()
        .map(|outcome| outcome.error.clone())
        .collect()
}

#[tokio::test]
async fn core_reads_and_writes_the_workspace_during_a_turn() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("report.txt"), "ready").unwrap();
    fs::write(folder.path().join("large.txt"), "more than ten bytes").unwrap();
    let core = FakeCore::start().await;
    let channel = core.channel(assignment("bedrock", &[]));

    let shared = share(
        &channel,
        Some(Arc::new(LocalFiles::new(folder.path().to_owned()))),
    )
    .await
    .unwrap();
    assert_eq!(shared.instructions, "Be brief.\n\nShare files with `share_file`.");
    assert!(core.has(&Progress::Ready));

    let read = request(FileOperation::Read, "report.txt", true);
    let written = request(FileOperation::Write, "nested/new.txt", true);
    let kept = request(FileOperation::Write, "report.txt", false);
    core.records().files.insert(written.identifier, b"new".to_vec());
    let identifier = read.identifier;
    let requests = vec![
        read,
        written,
        kept,
        request(FileOperation::Read, "large.txt", true),
        request(FileOperation::Read, "missing.txt", true),
        request(FileOperation::Read, "../outside.txt", true),
    ];

    let errors = outcomes(&core, requests).await;

    assert_eq!(core.records().files[&identifier], b"ready");
    assert_eq!(fs::read(folder.path().join("nested/new.txt")).unwrap(), b"new");
    assert_eq!(fs::read(folder.path().join("report.txt")).unwrap(), b"ready");
    assert_eq!(
        errors,
        [
            None,
            None,
            None,
            Some("it's larger than 10 bytes".to_owned()),
            Some("it doesn't exist".to_owned()),
            Some("it must be a path inside the workspace".to_owned()),
        ]
    );
}

#[tokio::test]
async fn links_cannot_lead_out_of_the_workspace() {
    let outside = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    symlink(outside.path(), folder.path().join("link")).unwrap();
    symlink(outside.path().join("later.txt"), folder.path().join("dangling")).unwrap();
    let files = LocalFiles::new(folder.path().to_owned());

    for path in ["link/file.txt", "dangling", "/etc/passwd", "."] {
        let refused = files.write(path, Bytes::from_static(b"no")).await;
        assert!(matches!(refused, Err(FileError::Outside)), "{path}: {refused:?}");
    }
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}
