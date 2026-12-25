use std::env;
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use tanuki_provider::SetupError;
use tokio::process::Command;
use tokio::time::{sleep, timeout};

use crate::fake_core::FakeCore;
use crate::fake_provider::FakeProvider;
use crate::fakes::{TOKEN, assignment};

tanuki_provider::provider!("example", weather);

async fn weather() -> Result<FakeProvider, SetupError> {
    let provider = FakeProvider::default();
    provider.says("Rain.");
    Ok(provider)
}

#[tokio::test(flavor = "multi_thread")]
async fn worker_process() {
    if env::var_os("TANUKI_WORKER_URL").is_some() {
        assert_eq!(tanuki_worker::run().await, ExitCode::SUCCESS);
    }
}

#[tokio::test]
async fn a_worker_process_serves_until_it_is_terminated() {
    let core = FakeCore::start().await;
    core.records().assignments.push_back(assignment("example", &[]));

    let mut worker = Command::new(env::current_exe().unwrap())
        .args(["--exact", "binary::worker_process"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TANUKI_WORKER_URL", &core.url)
        .env("TANUKI_WORKER_TOKEN", TOKEN)
        .env("TANUKI_WORKER_PROVIDER", "example")
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let completed = async {
        while core.result().is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), completed).await.unwrap();

    let process = worker.id().unwrap().to_string();
    Command::new("kill").args(["-TERM", &process]).status().await.unwrap();
    let status = timeout(Duration::from_secs(10), worker.wait()).await.unwrap();

    assert!(status.unwrap().success());
    assert_eq!(core.result().unwrap().output, "Rain.");
}
