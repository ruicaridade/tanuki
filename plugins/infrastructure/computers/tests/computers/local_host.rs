use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum_server::Handle;
use axum_server::tls_rustls::RustlsConfig;
use rustls::crypto::aws_lc_rs;
use tanuki::axum::extract::{Request, State};
use tanuki::axum::middleware::{Next, from_fn_with_state};
use tanuki::axum::response::Response;
use tanuki_adapter::protocol::{IsolationLevel, IsolationOffer, MachineName, MachineStart, MachineState};
use tanuki_adapter::{Adapter, AdapterError, Connection, Result, async_trait};
use tanuki_computer::browser::Browser;
use tanuki_computer::disk::Disk;
use tanuki_computer::files::Files;
use tanuki_computer::jobs::Jobs;
use tanuki_computer::network::Guard;
use tanuki_computer::routes::{Computer, router};
use tanuki_computer::skills::Skills;
use tanuki_computer::tools::FileTools;
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;

pub const TOKEN: &str = "a-token-that-only-the-tests-may-use";

struct Pod {
    address: SocketAddr,
    jobs: Arc<Jobs>,
    server: Handle<SocketAddr>,
    sweeping: JoinHandle<()>,
}

impl Pod {
    async fn stop(self) {
        self.server.shutdown();
        self.sweeping.abort();
        self.jobs.stop_all().await;
    }
}

#[derive(Default)]
struct Shelf {
    pods: BTreeMap<String, Pod>,
    disks: BTreeMap<String, TempDir>,
    refusal: Option<String>,
    ended: BTreeMap<String, String>,
}

pub struct LocalHost {
    address: OnceLock<SocketAddr>,
    disk_bytes: u64,
    shelf: Mutex<Shelf>,
    pub examinations: watch::Sender<bool>,
    examined: Arc<AtomicUsize>,
}

type Gate = (watch::Receiver<bool>, Arc<AtomicUsize>);

impl LocalHost {
    pub async fn start(disk_bytes: u64) -> Arc<Self> {
        let host = Arc::new(Self {
            address: OnceLock::new(),
            disk_bytes,
            shelf: Mutex::default(),
            examinations: watch::Sender::new(true),
            examined: Arc::default(),
        });

        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        host.address.set(listener.local_addr().unwrap()).unwrap();
        tokio::spawn(axum::serve(listener, tanuki_adapter::router(host.clone(), TOKEN)).into_future());
        host
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address.get().unwrap())
    }

    pub fn examined(&self) -> usize {
        self.examined.load(Ordering::SeqCst)
    }

    pub async fn refuse(&self, reason: Option<&str>) {
        self.shelf.lock().await.refusal = reason.map(ToOwned::to_owned);
    }

    pub async fn running(&self) -> Vec<String> {
        self.shelf.lock().await.pods.keys().cloned().collect()
    }

    pub async fn home(&self, name: &str) -> PathBuf {
        self.shelf.lock().await.disks[name].path().to_owned()
    }

    pub async fn crash(&self, name: &str) {
        self.shelf.lock().await.pods.remove(name).unwrap().stop().await;
    }
}

async fn pause_examination(
    State((mut allowed, examined)): State<Gate>,
    request: Request,
    next: Next,
) -> Response {
    if request.uri().query().is_some_and(|query| query.contains("measure=true")) {
        examined.fetch_add(1, Ordering::SeqCst);
        allowed.wait_for(|allowed| *allowed).await.unwrap();
    }

    next.run(request).await
}

#[async_trait]
impl Adapter for LocalHost {
    async fn isolation(&self) -> Result<Vec<IsolationOffer>> {
        Ok(vec![IsolationOffer { level: IsolationLevel::Container, name: "process".to_owned() }])
    }

    fn revision(&self, _browser: bool) -> String {
        "local".to_owned()
    }

    async fn start(&self, name: &MachineName, machine: MachineStart) -> Result {
        let mut shelf = self.shelf.lock().await;
        if let Some(reason) = shelf.refusal.clone() {
            shelf.ended.insert(name.to_string(), reason);
            return Ok(());
        }

        let disk = shelf.disks.entry(name.to_string()).or_insert_with(|| tempfile::tempdir().unwrap());
        let (home, run) = (disk.path().to_owned(), disk.path().join(".run"));
        std::fs::create_dir_all(run.join("logs")).unwrap();

        let disk = Arc::new(Disk::new(home.clone(), self.disk_bytes));
        let jobs = Arc::new(Jobs::new(home.clone(), run.clone(), disk.clone()));
        let computer = Arc::new(Computer {
            browser: Arc::new(Browser::new("chromium".into(), home.clone(), Duration::from_secs(120))),
            token: machine.access.token.clone(),
            guard: Guard::open(true),
            jobs: jobs.clone(),
            disk,
            files: Files::open(&home, &run).unwrap(),
            tools: FileTools::new(home),
            skills: Skills(run.join("skills")),
        });

        aws_lc_rs::default_provider().install_default().ok();
        let (certificate, key) = (&machine.access.certificate, &machine.access.key);
        let tls = RustlsConfig::from_pem(certificate.clone().into(), key.clone().into()).await.unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let gate = (self.examinations.subscribe(), self.examined.clone());
        let routes = router(computer).layer(from_fn_with_state(gate, pause_examination));
        let server = Handle::new();
        let serving = axum_server::from_tcp_rustls(listener, tls).unwrap().handle(server.clone());
        tokio::spawn(serving.serve(routes.into_make_service()));

        let swept = jobs.clone();
        let sweeping = tokio::spawn(async move { swept.sweep().await });
        shelf.pods.insert(name.to_string(), Pod { address, jobs, server, sweeping });
        Ok(())
    }

    async fn state(&self, name: &MachineName) -> Result<MachineState> {
        let shelf = self.shelf.lock().await;

        Ok(match (shelf.pods.get(&**name), shelf.ended.get(&**name)) {
            (Some(_), _) => MachineState::Running,
            (None, Some(reason)) => MachineState::Ended { reason: reason.clone() },
            (None, None) => MachineState::Missing,
        })
    }

    async fn stop(&self, name: &MachineName) -> Result {
        let mut shelf = self.shelf.lock().await;
        shelf.ended.remove(&**name);

        if let Some(pod) = shelf.pods.remove(&**name) {
            pod.stop().await;
        }
        Ok(())
    }

    async fn connect(&self, name: &MachineName) -> Result<Box<dyn Connection>> {
        let address = self.shelf.lock().await.pods.get(&**name).map(|pod| pod.address);
        let connection = TcpStream::connect(address.ok_or(AdapterError::NotRunning)?).await;
        Ok(Box::new(connection.map_err(|_| AdapterError::NotRunning)?))
    }

    async fn erase(&self, name: &MachineName) -> Result {
        self.shelf.lock().await.disks.remove(&**name);
        Ok(())
    }

    async fn clean(&self) -> Result {
        Ok(())
    }
}
