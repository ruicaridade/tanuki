use std::env;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use k8s_openapi::api::core::v1::{ContainerStatus, PersistentVolumeClaim, Pod, PodStatus, Secret};
use k8s_openapi::api::node::v1::RuntimeClass;
use kube::api::{Api, DeleteParams, ListParams, ObjectMeta, PostParams};
use kube::{Client, Config};
use tanuki_adapter::protocol::{
    COMPUTER_PORT, IsolationOffer, MachineName, MachinePurpose, MachineStart, MachineState,
};
use tanuki_adapter::{Adapter, AdapterError, Connection, Result, async_trait};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::{Instant, sleep};

use crate::isolation::{Choice, Runtime};
use crate::manifests::{self, CODE, PURPOSE_LABEL, Planned};
use crate::settings::Settings;

const METADATA_SERVICE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 80);
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
const ERASE_LIMIT: Duration = Duration::from_secs(60);
const ERASE_PAUSE: Duration = Duration::from_millis(500);
const CODE_LASTS: TimeDelta = TimeDelta::minutes(30);
const GRACE_SECONDS: u32 = 5;

pub struct Cluster {
    client: Client,
    settings: Settings,
}

impl Cluster {
    pub async fn connect(settings: Settings) -> Result<Self> {
        let mut configuration = Config::infer().await.map_err(unanswered)?;
        configuration.connect_timeout = Some(CONNECT_LIMIT);
        configuration.read_timeout = Some(ANSWER_LIMIT);

        Ok(Self { client: Client::try_from(configuration).map_err(unanswered)?, settings })
    }

    fn pods(&self) -> Api<Pod> {
        Api::namespaced(self.client.clone(), &self.settings.namespace)
    }

    fn disks(&self) -> Api<PersistentVolumeClaim> {
        Api::namespaced(self.client.clone(), &self.settings.namespace)
    }

    fn secrets(&self) -> Api<Secret> {
        Api::namespaced(self.client.clone(), &self.settings.namespace)
    }

    async fn choices(&self) -> Result<Vec<Choice>> {
        let mut classes = Vec::new();

        if self.settings.isolation.needs_classes() {
            let found: Api<RuntimeClass> = Api::all(self.client.clone());
            let found = found.list(&ListParams::default()).await.map_err(unanswered)?;
            classes.extend(found.items.into_iter().filter_map(|class| class.metadata.name));
        }

        Ok(self.settings.isolation.available(&classes))
    }

    async fn blocked(&self, runtime: Runtime) -> Result<String> {
        let metadata = runtime.check().is_none().then_some(METADATA_SERVICE);
        let mut blocked: Vec<_> = [metadata, api_address()].into_iter().flatten().collect();

        for name in &self.settings.blocked_addresses {
            let unknown = |error| AdapterError::Failed(format!("{name} can't be blocked: {error}"));
            blocked.extend(lookup_host(name).await.map_err(unknown)?);
        }

        Ok(blocked.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
    }

    async fn has_disk(&self, name: &str) -> Result<bool> {
        let found = self.disks().list_metadata(&only(name)).await.map_err(unanswered)?;
        Ok(!found.items.is_empty())
    }

    async fn remove(&self, name: &str) -> Result {
        let ours = only(name);
        let soon = DeleteParams::default().grace_period(GRACE_SECONDS);
        self.pods().delete_collection(&soon, &ours).await.map_err(unanswered)?;
        self.secrets().delete_collection(&DeleteParams::default(), &ours).await.map_err(unanswered)?;
        Ok(())
    }
}

#[async_trait]
impl Adapter for Cluster {
    async fn isolation(&self) -> Result<Vec<IsolationOffer>> {
        Ok(self.choices().await?.iter().map(Choice::offer).collect())
    }

    fn revision(&self, browser: bool) -> String {
        self.settings.image(browser)
    }

    async fn start(&self, name: &MachineName, machine: MachineStart) -> Result {
        let choices = self.choices().await?;
        let choice = choices.iter().find(|choice| choice.level() == machine.isolation);
        let choice = choice.ok_or_else(|| {
            AdapterError::NotOffered("the cluster no longer has the isolation this computer needs".to_owned())
        })?;
        let planned = Planned {
            settings: &self.settings,
            name,
            machine: &machine,
            choice,
            blocked: &self.blocked(choice.runtime).await?,
        };
        let creation = PostParams::default();

        if machine.purpose == MachinePurpose::Bot {
            let disk = manifests::disk(&planned).map_err(unbuildable)?;
            unless(self.disks().create(&creation, &disk).await, 409)?;
            if !self.has_disk(name).await? {
                return Err(AdapterError::Failed(format!("{name} is a disk that something else made")));
            }
        }

        let pod = manifests::pod(&planned).map_err(unbuildable)?;
        let secret = manifests::secret(&planned).map_err(unbuildable)?;
        self.secrets().create(&creation, &secret).await.map_err(unanswered)?;
        self.pods().create(&creation, &pod).await.map_err(unanswered)?;
        Ok(())
    }

    async fn state(&self, name: &MachineName) -> Result<MachineState> {
        Ok(match self.pods().get_opt(name).await.map_err(unanswered)? {
            Some(pod) => state_of(&pod),
            None => MachineState::Missing,
        })
    }

    async fn connect(&self, name: &MachineName) -> Result<Box<dyn Connection>> {
        let pod = self.pods().get_opt(name).await.map_err(unanswered)?.filter(|pod| is_ours(&pod.metadata));
        let address = pod.as_ref().and_then(running_at).ok_or(AdapterError::NotRunning)?;
        let connection =
            TcpStream::connect((address, COMPUTER_PORT)).await.map_err(|_| AdapterError::NotRunning)?;

        connection.set_nodelay(true).ok();
        Ok(Box::new(connection))
    }

    async fn stop(&self, name: &MachineName) -> Result {
        self.remove(name).await
    }

    async fn erase(&self, name: &MachineName) -> Result {
        self.disks().delete_collection(&DeleteParams::default(), &only(name)).await.map_err(unanswered)?;
        let deadline = Instant::now() + ERASE_LIMIT;

        while self.has_disk(name).await? {
            if Instant::now() > deadline {
                return Err(AdapterError::Failed("the disk wouldn't go away".to_owned()));
            }
            sleep(ERASE_PAUSE).await;
        }

        Ok(())
    }

    async fn clean(&self) -> Result {
        let code = ListParams::default().labels(&format!("{PURPOSE_LABEL}={CODE}"));
        let pods = self.pods().list(&code).await.map_err(unanswered)?;

        for name in pods.items.iter().map(|pod| &pod.metadata).filter(|pod| is_old(pod)) {
            self.remove(name.name.as_deref().unwrap_or_default()).await?;
        }

        Ok(())
    }
}

fn only(name: &str) -> ListParams {
    ListParams::default().labels(PURPOSE_LABEL).fields(&format!("metadata.name={name}"))
}

fn api_address() -> Option<SocketAddr> {
    let host = env::var("KUBERNETES_SERVICE_HOST").ok()?.parse().ok()?;
    let port = env::var("KUBERNETES_SERVICE_PORT").ok()?.parse().ok()?;
    Some(SocketAddr::new(host, port))
}

fn is_old(metadata: &ObjectMeta) -> bool {
    let created = metadata.creation_timestamp.as_ref();
    let seconds = created.map_or(0, |created| created.0.as_second());
    Utc::now().timestamp() - seconds > CODE_LASTS.num_seconds()
}

fn state_of(pod: &Pod) -> MachineState {
    if pod.metadata.deletion_timestamp.is_some() {
        return MachineState::Starting { reason: Some("the old computer is still stopping".to_owned()) };
    }

    let Some(status) = &pod.status else { return MachineState::Starting { reason: None } };
    let container = status.container_statuses.iter().flatten().next();

    match status.phase.as_deref() {
        Some("Succeeded" | "Failed") => MachineState::Ended { reason: ending(status, container) },
        _ if running_at(pod).is_some() => MachineState::Running,
        _ => MachineState::Starting { reason: delay(status, container) },
    }
}

fn is_ours(metadata: &ObjectMeta) -> bool {
    metadata.labels.as_ref().is_some_and(|labels| labels.contains_key(PURPOSE_LABEL))
}

fn running_at(pod: &Pod) -> Option<IpAddr> {
    let status = pod.status.as_ref().filter(|status| status.phase.as_deref() == Some("Running"))?;
    status.container_statuses.iter().flatten().next()?.state.as_ref()?.running.as_ref()?;
    status.pod_ip.as_ref()?.parse().ok()
}

fn ending(status: &PodStatus, container: Option<&ContainerStatus>) -> String {
    let ended = container.and_then(|container| container.state.as_ref()?.terminated.as_ref());

    match (ended.and_then(|ended| ended.reason.as_deref()), &status.message, &status.reason) {
        (Some("OOMKilled"), ..) => "it ran out of memory".to_owned(),
        (_, Some(message), _) => message.clone(),
        (Some(reason), ..) => format!("it stopped: {reason}"),
        (None, None, Some(reason)) => format!("it stopped: {reason}"),
        (None, None, None) => "it stopped".to_owned(),
    }
}

fn delay(status: &PodStatus, container: Option<&ContainerStatus>) -> Option<String> {
    let waiting = container.and_then(|container| container.state.as_ref()?.waiting.as_ref());
    let pulling = waiting.filter(|waiting| waiting.reason.as_deref() != Some("ContainerCreating"));

    if let Some(waiting) = pulling {
        let reason = waiting.reason.as_deref().unwrap_or_default();
        return Some(format!("{reason}: {}", waiting.message.as_deref().unwrap_or_default()));
    }

    let mut conditions = status.conditions.iter().flatten();
    let unscheduled =
        conditions.find(|condition| condition.type_ == "PodScheduled" && condition.status == "False")?;
    Some(format!("no node has room for it: {}", unscheduled.message.as_deref().unwrap_or_default()))
}

fn unless<T>(outcome: kube::Result<T>, expected: u16) -> Result {
    match outcome {
        Err(kube::Error::Api(status)) if status.code == expected => Ok(()),
        outcome => Ok(outcome.map(drop).map_err(unanswered)?),
    }
}

fn unanswered(error: impl std::error::Error) -> AdapterError {
    AdapterError::Failed(format!("Kubernetes answered: {error}"))
}

fn unbuildable(error: serde_json::Error) -> AdapterError {
    AdapterError::Failed(format!("the settings don't make a valid pod: {error}"))
}
