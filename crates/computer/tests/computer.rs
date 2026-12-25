use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use rcgen::generate_simple_self_signed;
use reqwest::{Certificate, Client, Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tanuki_protocol::{ComputerHealth, JOB_HEADER, JobState, JobStatus, ToolMessage};
use tempfile::TempDir;
use tokio::time::sleep;
use uuid::Uuid;

const PROGRAM: &str = env!("CARGO_BIN_EXE_tanuki-computer");
const TOKEN: &str = "a-token";

struct Computer {
    process: Child,
    client: Client,
    address: String,
    folder: TempDir,
}

impl Computer {
    async fn start(blocked: Option<&TcpListener>) -> Self {
        Self::with_disk(blocked, u64::MAX).await
    }

    async fn with_disk(blocked: Option<&TcpListener>, disk_bytes: u64) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let temporary = folder.path().join("tmp");
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&temporary).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let own = generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let blocked = blocked.map(|listener| listener.local_addr().unwrap().to_string());

        let process = Command::new(PROGRAM)
            .env("TANUKI_COMPUTER_TOKEN", TOKEN)
            .env("TANUKI_COMPUTER_CERTIFICATE", own.cert.pem())
            .env("TANUKI_COMPUTER_KEY", own.signing_key.serialize_pem())
            .env("TANUKI_COMPUTER_BLOCKED", blocked.unwrap_or_default())
            .env("TANUKI_COMPUTER_HOME", &home)
            .env("TMPDIR", &temporary)
            .env("TANUKI_COMPUTER_DISK_BYTES", disk_bytes.to_string())
            .env("TANUKI_COMPUTER_RUN", folder.path().join("run"))
            .env("TANUKI_COMPUTER_PORT", port.to_string())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let client = Client::builder()
            .tls_certs_only([Certificate::from_pem(own.cert.pem().as_bytes()).unwrap()])
            .build()
            .unwrap();
        let computer = Self { process, client, address: format!("https://localhost:{port}"), folder };

        for _ in 0..200 {
            if computer.request(Method::GET, "health").send().await.is_ok() {
                return computer;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("the computer didn't answer");
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}/{path}", self.address)).bearer_auth(TOKEN)
    }

    async fn health(&self) -> ComputerHealth {
        self.request(Method::GET, "health").send().await.unwrap().json().await.unwrap()
    }

    async fn start_job(&self, job: Uuid, start: Value) -> JobStatus {
        let reply = self.request(Method::PUT, &format!("jobs/{job}")).json(&start).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        reply.json().await.unwrap()
    }

    async fn read(&self, job: Uuid, query: &str) -> (JobStatus, String) {
        let path = format!("jobs/{job}/output?{query}");
        let reply = self.request(Method::GET, &path).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let status = serde_json::from_str(reply.headers()[JOB_HEADER].to_str().unwrap()).unwrap();
        (status, reply.text().await.unwrap())
    }

    async fn write(&self, job: Uuid, query: &str, body: String) {
        let path = format!("jobs/{job}/input?{query}");
        let reply = self.request(Method::POST, &path).body(body).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::NO_CONTENT);
    }

    async fn shell(&self, script: &str) -> (JobStatus, String) {
        let job = Uuid::new_v4();
        self.start_job(job, json!({"arguments": ["bash", "-c", script]})).await;

        loop {
            let (status, output) = self.read(job, "from=1000000000&wait=10").await;
            if !status.is_running() {
                assert!(output.is_empty());
                return self.read(job, "from=0").await;
            }
        }
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        Command::new("kill").arg(self.process.id().to_string()).status().unwrap();
        self.process.wait().unwrap();
    }
}

#[tokio::test]
async fn a_command_runs_once_and_keeps_its_output() {
    let computer = Computer::start(None).await;
    let job = Uuid::new_v4();
    let start = json!({"arguments": ["bash", "-c", "echo ran >> count; echo out; echo err >&2; exit 3"]});

    computer.start_job(job, start.clone()).await;
    computer.start_job(job, start).await;
    let (_, _) = computer.read(job, "from=8&wait=10").await;
    let (status, output) = computer.read(job, "from=0&wait=10").await;

    assert_eq!((status.state, output.as_str()), (JobState::Exited { code: 3 }, "out\nerr\n"));
    assert_eq!(computer.shell("cat count").await.1, "ran\n");
}

#[tokio::test]
async fn a_server_outlives_its_command_and_a_later_one_stops_it() {
    let computer = Computer::start(None).await;
    let server = json!({"arguments": ["sleep", "300"], "kind": "background"});

    let started = computer.start_job(Uuid::new_v4(), server).await;
    computer.shell("setsid sleep 301 & echo left").await;
    assert_eq!(computer.health().await.background, 2);

    let script = format!("pkill -f '^sleep 301'; kill -- -{}", started.process);
    assert_eq!(computer.shell(&script).await.0.state, JobState::Exited { code: 0 });
    sleep(Duration::from_millis(300)).await;
    assert_eq!(computer.health().await.background, 0);
}

#[tokio::test]
async fn a_late_command_ends_and_a_turn_takes_its_commands_along() {
    let computer = Computer::start(None).await;
    let (late, turn, job) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    computer.start_job(late, json!({"arguments": ["sleep", "300"], "limit_seconds": 1})).await;
    computer
        .start_job(job, json!({"arguments": ["bash", "-c", "setsid sleep 302 & sleep 303"], "turn": turn}))
        .await;
    let ended = computer.request(Method::DELETE, &format!("jobs?turn={turn}")).send().await.unwrap();

    assert_eq!(ended.status(), StatusCode::NO_CONTENT);
    assert_eq!(computer.read(job, "from=0&wait=10").await.0.state, JobState::Stopped);
    assert_eq!(computer.read(late, "from=0&wait=10").await.0.state, JobState::TimedOut);
    assert_eq!(computer.shell("pgrep -f '^sleep 302'").await.1, "");
}

#[tokio::test]
async fn an_agent_talks_and_calls_tools_over_the_same_line() {
    let computer = Computer::start(None).await;
    let job = Uuid::new_v4();
    let script =
        format!("read line; echo \"heard $line\"; echo '{{\"id\":1}}' | (cat; sleep 5) | {PROGRAM} tools");

    computer.start_job(job, json!({"arguments": ["bash", "-c", script], "kind": "agent"})).await;
    computer.write(job, "at=0", "hello\n".to_owned()).await;
    computer.write(job, "at=0", "hello\n".to_owned()).await;
    assert_eq!(computer.read(job, "from=0&wait=10").await.1, "heard hello\n");

    let (_, call) = computer.read(job, "stream=tools&from=0&wait=10").await;
    let call: ToolMessage = serde_json::from_str(&call).unwrap();
    assert_eq!(call.message, "{\"id\":1}");

    let answer = ToolMessage { message: "{\"id\":1,\"result\":{}}".to_owned(), ..call };
    computer.write(job, "stream=tools&at=0", json!(answer).to_string()).await;
    assert_eq!(computer.read(job, "from=12&wait=10").await.1, "{\"id\":1,\"result\":{}}\n");

    let (outsider, _) =
        computer.shell(&format!("TANUKI_TOOLS_SOCKET=../run/tools.sock timeout 2 {PROGRAM} tools")).await;
    assert_ne!(outsider.state, JobState::TimedOut);
    assert_eq!(computer.read(job, "stream=tools&from=0").await.1.lines().count(), 1);
}

#[tokio::test]
async fn commands_cannot_read_the_program_that_runs_them() {
    let computer = Computer::start(None).await;

    let (_, own) = computer.shell("env").await;
    let (_, all) = computer
        .shell("cat /proc/*/environ 2>/dev/null | tr '\\0' '\\n' | grep ^TANUKI_COMPUTER_TOKEN")
        .await;
    let read =
        computer.request(Method::GET, "files?path=/proc/self/environ&limit=100000").send().await.unwrap();

    let call = json!({"turn": Uuid::new_v4(), "arguments": {"path": "/proc/self/environ"}});
    let shown = computer.request(Method::POST, "tools/read").json(&call).send().await.unwrap();

    assert!(!own.contains("TANUKI_COMPUTER"));
    assert!(!shown.text().await.unwrap().contains(TOKEN));
    assert!(all.is_empty());
    assert_ne!(read.status(), StatusCode::OK);
}

#[tokio::test]
async fn files_and_file_tools_share_the_home_folder() {
    let computer = Computer::start(None).await;
    let turn = Uuid::new_v4();

    let written = computer.request(Method::PUT, "files?path=notes/a.txt").body("one\n").send().await.unwrap();
    assert_eq!(written.status(), StatusCode::NO_CONTENT);
    let kept = computer.request(Method::PUT, "files?path=notes/a.txt&keep=true").body("two\n").send().await;
    assert_eq!(kept.unwrap().status(), StatusCode::NO_CONTENT);

    let call = json!({"turn": turn, "arguments": {"path": "notes/a.txt"}});
    let shown = computer.request(Method::POST, "tools/read").json(&call).send().await.unwrap();
    assert!(shown.text().await.unwrap().contains("one"));
    assert_eq!(std::fs::read(computer.folder.path().join("home/notes/a.txt")).unwrap(), b"one\n");
}

#[tokio::test]
async fn files_outside_the_bots_folders_stay_closed() {
    let computer = Computer::start(None).await;
    let folder = computer.folder.path().display();
    let secret = computer.folder.path().join("secret");
    std::fs::write(&secret, "secret").unwrap();
    let script = "ln -s ../secret link; ln -s .. up; ln -s /proc/self/environ own; mkfifo pipe; \
                  mkdir real; ln -s real inside; echo one > real/a.txt; echo two > \"$TMPDIR/b.txt\"";
    computer.shell(script).await;

    let get = async |path: &str| {
        let reply = computer.request(Method::GET, "files").query(&[("path", path), ("limit", "1000")]);
        let reply = reply.send().await.unwrap();
        (reply.status(), reply.text().await.unwrap())
    };
    let put = async |path: &str| {
        let reply = computer.request(Method::PUT, "files").query(&[("path", path)]).body("changed");
        reply.send().await.unwrap().status()
    };

    let refused = StatusCode::UNPROCESSABLE_ENTITY;
    let above = format!("{folder}/home/../secret");
    for path in ["../secret", &format!("{folder}/secret"), &above, "link", "up/secret", "own", "pipe"] {
        assert_eq!(get(path).await.0, refused, "{path}");
    }
    for path in ["../secret", &format!("{folder}/secret"), &above, "up/secret", "up/new"] {
        assert_eq!(put(path).await, refused, "{path}");
    }
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");
    assert!(!computer.folder.path().join("new").exists());

    assert_eq!(get("inside/a.txt").await.1, "one\n");
    assert_eq!(get(&format!("{folder}/home/real/a.txt")).await.1, "one\n");
    assert_eq!(get(&format!("{folder}/tmp/b.txt")).await.1, "two\n");
    assert_eq!(put(&format!("{folder}/tmp/new/c.txt")).await, StatusCode::NO_CONTENT);
    assert_eq!(get("missing").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_command_cannot_swap_its_log_for_another_file() {
    let computer = Computer::start(None).await;
    let script = r#"echo out; log=$(echo ../run/logs/*.log); rm "$log"; mkfifo "$log"; echo more"#;

    assert_eq!(computer.shell(script).await.1, "out\nmore\n");
}

#[tokio::test]
async fn nothing_runs_until_the_network_is_closed() {
    let open = TcpListener::bind("127.0.0.1:0").unwrap();
    let computer = Computer::start(Some(&open)).await;
    let job = format!("jobs/{}", Uuid::new_v4());
    let start = json!({"arguments": ["true"]});

    let refused = computer.request(Method::PUT, &job).json(&start).send().await.unwrap();
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);

    drop(open);
    sleep(Duration::from_secs(1)).await;
    let started = computer.request(Method::PUT, &job).json(&start).send().await.unwrap();
    assert_eq!(started.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_command_that_outgrows_the_disk_is_stopped_and_cleaning_up_still_works() {
    let computer = Computer::with_disk(None, 64 << 20).await;

    let write = "for part in $(seq 100); do head -c 20M /dev/urandom > part-$part; sleep 0.5; done";
    let (status, _) = computer.shell(write).await;
    assert_eq!(status.state, JobState::DiskFull);

    let (status, _) = computer.shell("sleep 0.5; head -c 40M /dev/zero > more; stat -c %s more").await;
    assert_eq!(status.state, JobState::Exited { code: 0 });
    assert_eq!(std::fs::metadata(computer.folder.path().join("home/more")).unwrap().len(), 16 << 20);

    let (status, _) = computer.shell("sleep 3; rm part-*").await;
    assert_eq!(status.state, JobState::Exited { code: 0 });
}
