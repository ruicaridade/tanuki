mod manifests;

use std::env;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use k8s_openapi::api::core::v1::{ContainerStatus, PersistentVolumeClaim, Pod, PodStatus, Secret};
use k8s_openapi::api::node::v1::RuntimeClass;
use kube::api::{Api, DeleteParams, ListParams, ObjectMeta, PostParams};
use kube::{Client, Config};
use tanuki::prelude::*;
use tanuki::protocol::COMPUTER_PORT;
use tokio::time::{Instant, sleep};

use crate::errors::ComputerError;
use crate::host::{Host, Machine, MachineState, Purpose};
use crate::isolation::Choice;
use crate::kubernetes::manifests::{CODE, PURPOSE_LABEL};
use crate::settings::ComputersSettings;

const METADATA_SERVICE: &str = "169.254.169.254:80";
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
const ERASE_LIMIT: Duration = Duration::from_secs(60);
const ERASE_PAUSE: Duration = Duration::from_millis(500);
const CODE_LASTS: TimeDelta = TimeDelta::minutes(30);
const GRACE_SECONDS: u32 = 5;

pub struct Kubernetes {
    client: Client,
    settings: ComputersSettings,
    blocked: String,
}

impl Kubernetes {
    pub async fn connect(settings: &ComputersSettings) -> Result<Self> {
        let mut configuration = Config::infer().await.map_err(host_error)?;
        configuration.connect_timeout = Some(CONNECT_LIMIT);
        configuration.read_timeout = Some(ANSWER_LIMIT);

        Ok(Self {
            client: Client::try_from(configuration).map_err(host_error)?,
            settings: settings.clone(),
            blocked: blocked(settings),
        })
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
}

#[async_trait]
impl Host for Kubernetes {
    async fn choices(&self) -> Result<Vec<Choice>> {
        let mut classes = Vec::new();

        if self.settings.isolation.needs_classes() {
            let found: Api<RuntimeClass> = Api::all(self.client.clone());
            let found = found.list(&ListParams::default()).await.map_err(host_error)?;
            classes.extend(found.items.into_iter().filter_map(|class| class.metadata.name));
        }

        Ok(self.settings.isolation.available(&classes))
    }

    async fn start(&self, machine: &Machine) -> Result {
        let creation = PostParams::default();

        if machine.purpose == Purpose::Bot {
            let disk = manifests::disk(&self.settings, machine)?;
            unless(self.disks().create(&creation, &disk).await, 409)?;
        }

        let pod = manifests::pod(&self.settings, machine, &self.blocked)?;
        self.secrets().create(&creation, &manifests::secret(machine)?).await.map_err(host_error)?;
        self.pods().create(&creation, &pod).await.map_err(host_error)?;
        Ok(())
    }

    async fn state(&self, name: &str) -> Result<MachineState> {
        Ok(match self.pods().get_opt(name).await.map_err(host_error)? {
            Some(pod) => state_of(&pod),
            None => MachineState::Missing,
        })
    }

    async fn stop(&self, name: &str) -> Result {
        let soon = DeleteParams::default().grace_period(GRACE_SECONDS);
        unless(self.pods().delete(name, &soon).await, 404)?;
        unless(self.secrets().delete(name, &DeleteParams::default()).await, 404)
    }

    async fn erase(&self, name: &str) -> Result {
        let disks = self.disks();
        unless(disks.delete(name, &DeleteParams::default()).await, 404)?;
        let deadline = Instant::now() + ERASE_LIMIT;

        while disks.get_opt(name).await.map_err(host_error)?.is_some() {
            if Instant::now() > deadline {
                return Err(ComputerError::Host("the disk wouldn't go away".to_owned()).into());
            }
            sleep(ERASE_PAUSE).await;
        }

        Ok(())
    }

    async fn clean(&self) -> Result {
        let code = ListParams::default().labels(&format!("{PURPOSE_LABEL}={CODE}"));
        let pods = self.pods().list(&code).await.map_err(host_error)?;

        for name in pods.items.iter().map(|pod| &pod.metadata).filter(|pod| is_old(pod)) {
            self.stop(name.name.as_deref().unwrap_or_default()).await?;
        }

        Ok(())
    }
}

fn blocked(settings: &ComputersSettings) -> String {
    let api = env::var("KUBERNETES_SERVICE_HOST").ok().and_then(|host| host.parse::<IpAddr>().ok());
    let port = env::var("KUBERNETES_SERVICE_PORT").ok().and_then(|port| port.parse().ok());
    let api = api.zip(port).map(|(host, port)| SocketAddr::new(host, port).to_string());
    let chosen = settings.blocked_addresses.iter().map(ToString::to_string);

    [METADATA_SERVICE.to_owned()].into_iter().chain(api).chain(chosen).collect::<Vec<_>>().join(",")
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
    let running = container.and_then(|container| container.state.as_ref()?.running.as_ref()).is_some();
    let address = status.pod_ip.as_ref().and_then(|address| address.parse::<IpAddr>().ok());

    match (status.phase.as_deref(), address) {
        (Some("Succeeded" | "Failed"), _) => MachineState::Ended { reason: ending(status, container) },
        (Some("Running"), Some(address)) if running => {
            MachineState::Running { address: SocketAddr::new(address, COMPUTER_PORT).to_string() }
        }
        _ => MachineState::Starting { reason: delay(status, container) },
    }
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
        outcome => Ok(outcome.map(drop).map_err(host_error)?),
    }
}

fn host_error(error: impl std::error::Error) -> ComputerError {
    ComputerError::Host(format!("Kubernetes answered: {error}"))
}
