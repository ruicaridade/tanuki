use std::io::Read;
use std::sync::{Arc, Mutex};

use aws_sdk_s3::Client;
use aws_sdk_s3::config::retry::RetryConfig;
use aws_sdk_s3::config::{BehaviorVersion, Config, Credentials, Region};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{CONTENT_ENCODING, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::{Router, serve};
use flate2::read::GzDecoder;
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::hook::ArchivedEvent;
use tanuki_archive::{ArchiveBucket, ArchiveError};
use tokio::net::TcpListener;

#[derive(Clone, Debug, PartialEq)]
struct Upload {
    path: String,
    condition: String,
    encoding: String,
    body: Bytes,
}

#[derive(Default)]
struct Storage {
    answer: StatusCode,
    uploads: Vec<Upload>,
}

type Shared = Arc<Mutex<Storage>>;

async fn put(State(storage): State<Shared>, uri: Uri, headers: HeaderMap, body: Bytes) -> StatusCode {
    let header = |name| headers[name].to_str().unwrap().to_owned();
    let mut storage = storage.lock().unwrap();
    storage.uploads.push(Upload {
        path: uri.path().to_owned(),
        condition: header(IF_NONE_MATCH),
        encoding: header(CONTENT_ENCODING),
        body,
    });

    storage.answer
}

async fn storage() -> (Shared, ArchiveBucket) {
    let storage = Shared::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let configuration = Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new("eu-west-1"))
        .credentials_provider(Credentials::new("fake", "fake", None, None, "tests"))
        .endpoint_url(format!("http://{}", listener.local_addr().unwrap()))
        .force_path_style(true)
        .retry_config(RetryConfig::disabled())
        .build();
    let router = Router::new().fallback(put).with_state(storage.clone());
    tokio::spawn(async move { serve(listener, router).await.unwrap() });

    (storage, ArchiveBucket::new(Client::from_conf(configuration), "archive"))
}

fn event() -> ArchivedEvent {
    ArchivedEvent {
        id: Uuid::now_v7(),
        kind: "test.record.written".to_owned(),
        key: "unique".to_owned(),
        occurred_at: utc_now(),
        causation_id: None,
        correlation_id: Uuid::now_v7(),
        hops: 0,
        payload: "{}".to_owned(),
    }
}

fn unpacked(body: &Bytes) -> ArchivedEvent {
    let mut text = String::new();
    GzDecoder::new(&body[..]).read_to_string(&mut text).unwrap();

    assert!(text.ends_with('\n'));
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn a_repeated_upload_reuses_a_conditional_object() {
    let (storage, bucket) = storage().await;
    let event = event();

    bucket.store(std::slice::from_ref(&event)).await.unwrap();
    storage.lock().unwrap().answer = StatusCode::PRECONDITION_FAILED;
    bucket.store(std::slice::from_ref(&event)).await.unwrap();

    let uploads = storage.lock().unwrap().uploads.clone();
    assert_eq!(uploads.len(), 2);
    assert_eq!(uploads[0], uploads[1]);
    assert_eq!((uploads[0].condition.as_str(), uploads[0].encoding.as_str()), ("*", "gzip"));
    let day = event.occurred_at.date_naive();
    let key = format!("/archive/events/date={day}/type=test.record.written/{}.jsonl.gz", event.id.simple());
    assert_eq!(uploads[0].path.replace("%3D", "="), key);
    assert_eq!(
        serde_json::to_value(unpacked(&uploads[0].body)).unwrap(),
        serde_json::to_value(&event).unwrap()
    );
}

#[tokio::test]
async fn a_failed_upload_is_an_archive_error() {
    let (storage, bucket) = storage().await;
    storage.lock().unwrap().answer = StatusCode::SERVICE_UNAVAILABLE;

    let error = bucket.store(&[event()]).await.unwrap_err();

    assert!(matches!(error.find(), Some(ArchiveError::Upload { .. })));
}
