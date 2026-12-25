use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use reqwest::Client;
use tanuki_computer::disk::Disk;
use tanuki_computer::files::Files;
use tanuki_computer::jobs::Jobs;
use tanuki_computer::network::Guard;
use tanuki_computer::relay::listen as listen_for_tools;
use tanuki_computer::routes::{Computer, router};
use tanuki_computer::skills::Skills;
use tanuki_computer::tools::FileTools;
use tanuki_protocol::{JOB_HEADER, JobStart};
use tempfile::TempDir;

use crate::fakes::listen;

const TOKEN: &str = "computer-token";

pub struct FakeComputer {
    folder: TempDir,
    pub jobs: Arc<Jobs>,
    pub address: String,
}

impl FakeComputer {
    pub async fn start() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (home, run) = (folder.path().join("home"), folder.path().join("run"));
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(&run).unwrap();

        let disk = Arc::new(Disk::new(home.clone(), u64::MAX));
        let jobs = Arc::new(Jobs::new(home.clone(), run.clone(), disk.clone()));
        tokio::spawn(listen_for_tools(run.join("tools.sock"), jobs.clone()));
        let sweeping = jobs.clone();
        tokio::spawn(async move { sweeping.sweep().await });
        let computer = Computer {
            token: TOKEN.to_owned(),
            guard: Guard::open(true),
            jobs: jobs.clone(),
            disk,
            files: Files::open(&home, &run).unwrap(),
            tools: FileTools::new(home),
            skills: Skills(run.join("skills")),
        };

        Self { folder, jobs, address: listen(router(Arc::new(computer))).await }
    }

    pub fn home(&self) -> PathBuf {
        self.folder.path().join("home")
    }

    pub fn skills(&self) -> PathBuf {
        self.folder.path().join("run/skills")
    }

    pub fn keep_session(&self, path: impl AsRef<Path>) {
        let file = self.home().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
}

pub async fn forward(
    computer: &FakeComputer,
    method: Method,
    path: &str,
    uri: &Uri,
    mut body: Bytes,
) -> Response {
    if method == Method::PUT && path.starts_with("jobs/") {
        let mut start: JobStart = serde_json::from_slice(&body).unwrap();
        let programs = format!("{}/bin:{}", computer.home().display(), env!("PATH"));
        start.environment.insert("PATH".to_owned(), programs);
        body = serde_json::to_vec(&start).unwrap().into();
    }

    let address = &computer.address;
    let query = uri.query().map(|query| format!("?{query}")).unwrap_or_default();
    let sent = Client::new()
        .request(method, format!("{address}/{path}{query}"))
        .bearer_auth(TOKEN)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await;
    let Ok(reply) = sent else {
        return StatusCode::BAD_GATEWAY.into_response();
    };

    let status = reply.status();
    let mut headers = HeaderMap::new();
    if let Some(job) = reply.headers().get(JOB_HEADER) {
        headers.insert(JOB_HEADER, job.clone());
    }
    (status, headers, reply.bytes().await.unwrap()).into_response()
}
