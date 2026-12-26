use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bollard::container::LogOutput;
use bollard::errors::Error as DockerError;
use bollard::models::{
    ContainerInspectResponse, ContainerStateStatusEnum, ContainerSummary, Network, NetworkDisconnectRequest,
};
use bollard::query_parameters::{
    CreateContainerOptionsBuilder, CreateImageOptionsBuilder, InspectContainerOptions, InspectImageOptions,
    InspectNetworkOptions, ListContainersOptionsBuilder, ListNetworksOptionsBuilder,
    ListVolumesOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder, RemoveVolumeOptions,
    StartContainerOptions, StopContainerOptionsBuilder,
};
use chrono::{TimeDelta, Utc};
use futures::{StreamExt, TryStreamExt};
use tanuki_adapter::protocol::{IsolationOffer, MachineName, MachinePurpose, MachineStart, MachineState};
use tanuki_adapter::{Adapter, AdapterError, Connection, Result, async_trait};
use tokio::net::lookup_host;
use tokio::sync::Mutex as SlowMutex;
use tokio::task::AbortHandle;
use tokio::time::timeout;
use tracing::{info, warn};

use crate::containers::{
    self, CODE, COMPUTER, INSTALLATION, LINK, MACHINE, PLACE, PURPOSE, Planned, ROLE, joining,
};
use crate::facts::HostFacts;
use crate::gateway::{GatewayRequest, ask};
use crate::isolation::Isolation;
use crate::link::READY;
use crate::place::{NUMBERS, Place};
use crate::settings::Settings;

const METADATA_SERVICE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 80);
const LINK_LIMIT: Duration = Duration::from_secs(15);
const CODE_LASTS: TimeDelta = TimeDelta::minutes(30);
const LEFTOVERS_LAST: TimeDelta = TimeDelta::minutes(5);
const GRACE_SECONDS: i32 = 5;
const MOST_HOST_ENTRIES: usize = 24;

type Labels = HashMap<String, String>;

enum Progress {
    Working { task: AbortHandle, reason: Option<String> },
    Failed(String),
}

pub struct Docker(Arc<Host>);

struct Host {
    client: bollard::Docker,
    settings: Settings,
    progress: Mutex<BTreeMap<MachineName, Progress>>,
    admitting: SlowMutex<()>,
    taking_a_place: SlowMutex<()>,
}

impl Docker {
    pub async fn connect(settings: Settings) -> Result<Self> {
        let client = bollard::Docker::connect_with_unix_defaults().map_err(unanswered)?;
        let host = client.info().await.map_err(unanswered)?;

        if host.security_options.iter().flatten().any(|option| option.contains("rootless")) {
            let reason = "computers need a Docker that runs as root, because a rootless one can't close \
                          their network";
            return Err(AdapterError::Failed(reason.to_owned()));
        }

        Ok(Self(Arc::new(Host {
            client,
            settings,
            progress: Mutex::default(),
            admitting: SlowMutex::default(),
            taking_a_place: SlowMutex::default(),
        })))
    }

    pub async fn remove_everything(&self, disks: bool) -> Result {
        let host = &self.0;

        for container in host.containers(&[]).await? {
            host.remove_container(container.id.as_deref().unwrap_or_default()).await?;
        }
        for network in host.networks(&[]).await? {
            host.remove_network(&network).await?;
        }
        if disks {
            for disk in host.disks(&[]).await? {
                host.client.remove_volume(&disk, None::<RemoveVolumeOptions>).await.map_err(unanswered)?;
            }
        }

        info!(disks, "the computers are removed");
        Ok(())
    }
}

#[async_trait]
impl Adapter for Docker {
    async fn isolation(&self) -> Result<Vec<IsolationOffer>> {
        Ok(self.0.isolation().await?.iter().map(Isolation::offer).collect())
    }

    fn revision(&self, browser: bool) -> String {
        self.0.settings.image(browser)
    }

    async fn start(&self, name: &MachineName, machine: MachineStart) -> Result {
        let host = &self.0;
        let offered = host.isolation().await?;
        let isolation = offered.into_iter().find(|isolation| isolation.offer().level == machine.isolation);
        let isolation = isolation.ok_or_else(|| {
            AdapterError::NotOffered("this server no longer has the isolation this computer needs".to_owned())
        })?;

        HostFacts::read(&host.settings.facts).await.map_err(unguarded)?;
        let _one_at_a_time = host.admitting.lock().await;
        host.check_room(name, &machine).await?;

        let mut progress = host.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(progress.get(name), Some(Progress::Working { .. })) {
            return Ok(());
        }

        let task = tokio::spawn(host.clone().bring_up(name.clone(), machine, isolation)).abort_handle();
        progress.insert(name.clone(), Progress::Working { task, reason: None });
        Ok(())
    }

    async fn state(&self, name: &MachineName) -> Result<MachineState> {
        match self.0.progress.lock().unwrap_or_else(PoisonError::into_inner).get(name) {
            Some(Progress::Working { reason, .. }) => {
                return Ok(MachineState::Starting { reason: reason.clone() });
            }
            Some(Progress::Failed(reason)) => return Ok(MachineState::Ended { reason: reason.clone() }),
            None => {}
        }

        let Some(computer) = self.0.inspect(name, COMPUTER).await? else {
            return Ok(MachineState::Missing);
        };
        let state = state_of(&computer);
        let link = self.0.inspect(name, LINK).await?;

        Ok(match (state, link.as_ref().map(state_of)) {
            (MachineState::Running, Some(MachineState::Running)) => MachineState::Running,
            (MachineState::Running, _) => MachineState::Ended { reason: "it lost its network".to_owned() },
            (state, _) => state,
        })
    }

    async fn connect(&self, name: &MachineName) -> Result<Box<dyn Connection>> {
        let host = &self.0;
        let computer = host.inspect(name, COMPUTER).await?.ok_or(AdapterError::NotRunning)?;
        if state_of(&computer) != MachineState::Running {
            return Err(AdapterError::NotRunning);
        }

        let labels = computer.config.and_then(|config| config.labels).unwrap_or_default();
        let place = place_of(&labels).ok_or(AdapterError::NotRunning)?;
        let request = GatewayRequest::Pass { place };

        if let Ok(stream) = ask(&host.settings.socket, request).await {
            return Ok(Box::new(stream));
        }
        host.attach_gateway(name, place).await?;
        let stream = ask(&host.settings.socket, request).await.map_err(|_| AdapterError::NotRunning)?;
        Ok(Box::new(stream))
    }

    async fn stop(&self, name: &MachineName) -> Result {
        self.0.forget(name);
        self.0.take_down(name).await
    }

    async fn erase(&self, name: &MachineName) -> Result {
        for disk in self.0.disks(&[(MACHINE, name)]).await? {
            let removal = self.0.client.remove_volume(&disk, None::<RemoveVolumeOptions>).await;
            unless_missing(removal)?;
        }
        Ok(())
    }

    async fn clean(&self) -> Result {
        self.0.clean().await
    }
}

impl Host {
    async fn isolation(&self) -> Result<Vec<Isolation>> {
        let host = self.client.info().await.map_err(unanswered)?;
        let runtimes: Vec<String> = host.runtimes.unwrap_or_default().into_keys().collect();
        Ok(self.settings.isolation.available(&runtimes))
    }

    async fn processors(&self) -> Result<f64> {
        let host = self.client.info().await.map_err(unanswered)?;
        let count = host.ncpu.and_then(|count| u32::try_from(count).ok()).filter(|count| *count > 0);
        Ok(count.map_or(self.settings.cpus, |count| self.settings.cpus.min(count.into())))
    }

    async fn check_room(&self, name: &MachineName, machine: &MachineStart) -> Result {
        let mut names: Vec<String> = self
            .containers(&[(ROLE, COMPUTER)])
            .await?
            .into_iter()
            .filter_map(|computer| computer.labels?.remove(MACHINE))
            .collect();
        names.extend(self.starting());
        names.sort_unstable();
        names.dedup();
        names.retain(|one| *one != **name);

        let most = self.settings.most_computers.get();
        if names.len() >= most {
            return Err(AdapterError::TooMany(format!("this server runs at most {most} computers at once")));
        }
        if machine.purpose == MachinePurpose::Code {
            return Ok(());
        }

        let most = self.settings.most_disks.get();
        let full = self.disks(&[]).await?.len() >= most && self.disks(&[(MACHINE, name)]).await?.is_empty();
        if full {
            return Err(AdapterError::TooMany(format!("this server keeps at most {most} computers' disks")));
        }
        Ok(())
    }

    async fn bring_up(self: Arc<Self>, name: MachineName, machine: MachineStart, isolation: Isolation) {
        let outcome = self.build(&name, &machine, &isolation).await;

        if let Err(error) = &outcome {
            warn!(%name, %error, "a computer couldn't be started");
            if let Err(error) = self.take_down(&name).await {
                warn!(%name, %error, "what is left of it couldn't be removed");
            }
        }

        let mut progress = self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        match outcome {
            Ok(()) => progress.remove(&name),
            Err(error) => progress.insert(name, Progress::Failed(error.to_string())),
        };
    }

    async fn build(&self, name: &MachineName, machine: &MachineStart, isolation: &Isolation) -> Result {
        self.take_down(name).await?;
        self.fetch_image(name, &self.settings.link_image).await?;
        self.fetch_image(name, &self.settings.image(machine.browser.is_some())).await?;

        let facts = HostFacts::read(&self.settings.facts).await.map_err(unguarded)?;
        let blocked = self.blocked().await?;
        let mut planned = Planned {
            settings: &self.settings,
            name,
            machine,
            isolation,
            processors: self.processors().await?,
            place: Place { network: machine.network, number: *NUMBERS.start() },
            blocked: &blocked,
            host_addresses: &joined(&facts.addresses),
            host_ports: &joined(&facts.ports),
        };

        if machine.purpose == MachinePurpose::Bot {
            self.prepare_disk(&planned).await?;
        }

        self.take_a_place(&mut planned).await?;
        self.attach_gateway(name, planned.place).await?;

        let link = self.run(&planned.link_name(), planned.link()).await?;
        self.wait_for_link(&link).await?;
        self.run(&planned.full_name(), planned.computer(&link)).await?;
        Ok(())
    }

    async fn blocked(&self) -> Result<String> {
        let mut blocked = vec![METADATA_SERVICE];

        for name in &self.settings.blocked_addresses {
            let unknown = |error| AdapterError::Failed(format!("{name} can't be blocked: {error}"));
            blocked.extend(lookup_host(name).await.map_err(unknown)?);
        }

        Ok(joined(&blocked))
    }

    async fn fetch_image(&self, name: &MachineName, image: &str) -> Result {
        match self.client.inspect_image(image, None::<InspectImageOptions>).await {
            Ok(_) => return Ok(()),
            Err(error) if is_missing(&error) => {}
            Err(error) => return Err(unanswered(error)),
        }

        if let Some(Progress::Working { reason, .. }) =
            self.progress.lock().unwrap_or_else(PoisonError::into_inner).get_mut(name)
        {
            *reason = Some("its image is being downloaded".to_owned());
        }

        let options = CreateImageOptionsBuilder::default().from_image(image).build();
        let mut fetching = self.client.create_image(Some(options), None, None);
        while fetching.try_next().await.map_err(unanswered)?.is_some() {}
        Ok(())
    }

    async fn prepare_disk(&self, planned: &Planned<'_>) -> Result {
        let disk = self.client.create_volume(planned.disk()).await.map_err(unanswered)?;

        if disk.labels.get(INSTALLATION) != Some(&self.settings.installation) {
            return Err(AdapterError::Failed(format!("{} is a volume that something else made", disk.name)));
        }
        Ok(())
    }

    async fn take_a_place(&self, planned: &mut Planned<'_>) -> Result {
        let _one_at_a_time = self.taking_a_place.lock().await;
        let taken: Vec<Place> = self
            .networks(&[])
            .await?
            .iter()
            .filter_map(|network| place_of(network.labels.as_ref()?))
            .collect();

        for number in NUMBERS {
            planned.place.number = number;
            if taken.contains(&planned.place) {
                continue;
            }

            match self.client.create_network(planned.network()).await {
                Ok(_) => return Ok(()),
                Err(DockerError::DockerResponseServerError { message, .. })
                    if message.contains("overlap") => {}
                Err(error) => return Err(unanswered(error)),
            }
        }

        Err(AdapterError::Failed("no private network is left for another computer".to_owned()))
    }

    async fn attach_gateway(&self, name: &MachineName, place: Place) -> Result {
        let network = containers::full_name(&self.settings, name);
        let options = None::<InspectNetworkOptions>;
        let found = self.client.inspect_network(&network, options).await.map_err(unanswered)?;
        let attached = found
            .containers
            .iter()
            .flat_map(HashMap::values)
            .any(|one| one.name.as_deref() == Some(self.settings.gateway.as_str()));

        if !attached {
            let joining = joining(&self.settings, place);
            self.client.connect_network(&network, joining).await.map_err(unanswered)?;
        }

        let refused = |error| AdapterError::Failed(format!("the gateway doesn't work: {error}"));
        ask(&self.settings.socket, GatewayRequest::Refresh).await.map(drop).map_err(refused)
    }

    async fn run(&self, name: &str, container: bollard::models::ContainerCreateBody) -> Result<String> {
        let options = CreateContainerOptionsBuilder::default().name(name).build();
        let created = self.client.create_container(Some(options), container).await.map_err(unanswered)?;
        let options = None::<StartContainerOptions>;
        self.client.start_container(&created.id, options).await.map_err(unanswered)?;
        Ok(created.id)
    }

    async fn wait_for_link(&self, link: &str) -> Result {
        let options = LogsOptionsBuilder::default().follow(true).stdout(true).stderr(true).build();
        let mut logs = self.client.logs(link, Some(options));
        let mut said = String::new();

        let ready = timeout(LINK_LIMIT, async {
            while let Some(Ok(line)) = logs.next().await {
                if matches!(&line, LogOutput::StdOut { .. }) && line.to_string().contains(READY) {
                    return true;
                }
                said.push_str(&line.to_string());
            }
            false
        });

        if ready.await.unwrap_or_default() {
            return Ok(());
        }
        Err(AdapterError::Failed(format!("its network couldn't be prepared: {}", said.trim())))
    }

    async fn clean(&self) -> Result {
        let now = Utc::now().timestamp();
        let starting = self.starting();
        let containers = self.containers(&[]).await?;
        let older = |container: &ContainerSummary, than: TimeDelta| {
            now - container.created.unwrap_or(now) > than.num_seconds()
        };
        let label = |container: &ContainerSummary, key: &str| {
            container.labels.as_ref().and_then(|labels| labels.get(key)).cloned().unwrap_or_default()
        };
        let mut finished = Vec::new();
        let mut running = Vec::new();

        for container in &containers {
            let Ok(name) = MachineName::try_from(label(container, MACHINE)) else { continue };
            if starting.iter().any(|one| *one == *name) {
                continue;
            }

            if label(container, ROLE) == COMPUTER {
                match label(container, PURPOSE) == CODE && older(container, CODE_LASTS) {
                    true => finished.push(name),
                    false => running.extend(place_of_summary(container).map(|place| (name, place))),
                }
                continue;
            }

            let has_computer = containers
                .iter()
                .any(|other| label(other, ROLE) == COMPUTER && label(other, MACHINE) == *name);
            if !has_computer && older(container, LEFTOVERS_LAST) {
                finished.push(name);
            }
        }

        for name in finished {
            self.take_down(&name).await?;
        }
        for (name, place) in running {
            self.attach_gateway(&name, place).await?;
        }
        Ok(())
    }

    fn starting(&self) -> Vec<String> {
        let progress = self.progress.lock().unwrap_or_else(PoisonError::into_inner);
        let working = progress.iter().filter(|(_, progress)| matches!(progress, Progress::Working { .. }));
        working.map(|(name, _)| name.to_string()).collect()
    }

    fn forget(&self, name: &MachineName) {
        let forgotten = self.progress.lock().unwrap_or_else(PoisonError::into_inner).remove(name);

        if let Some(Progress::Working { task, .. }) = forgotten {
            task.abort();
        }
    }

    async fn take_down(&self, name: &MachineName) -> Result {
        for role in [COMPUTER, LINK] {
            for container in self.containers(&[(MACHINE, name), (ROLE, role)]).await? {
                self.remove_container(container.id.as_deref().unwrap_or_default()).await?;
            }
        }
        for network in self.networks(&[(MACHINE, name)]).await? {
            self.remove_network(&network).await?;
        }
        Ok(())
    }

    async fn remove_container(&self, id: &str) -> Result {
        let patiently = StopContainerOptionsBuilder::default().t(GRACE_SECONDS).build();
        self.client.stop_container(id, Some(patiently)).await.ok();
        let options = RemoveContainerOptionsBuilder::default().force(true).v(true).build();
        unless_missing(self.client.remove_container(id, Some(options)).await)
    }

    async fn remove_network(&self, network: &Network) -> Result {
        let id = network.id.as_deref().unwrap_or_default();
        let gateway =
            NetworkDisconnectRequest { container: self.settings.gateway.clone(), force: Some(true) };
        self.client.disconnect_network(id, gateway).await.ok();
        unless_missing(self.client.remove_network(id).await)
    }

    async fn inspect(&self, name: &MachineName, role: &str) -> Result<Option<ContainerInspectResponse>> {
        let found = self.containers(&[(MACHINE, name), (ROLE, role)]).await?;
        let Some(id) = found.into_iter().next().and_then(|container| container.id) else { return Ok(None) };

        match self.client.inspect_container(&id, None::<InspectContainerOptions>).await {
            Ok(container) => Ok(Some(container)),
            Err(error) if is_missing(&error) => Ok(None),
            Err(error) => Err(unanswered(error)),
        }
    }

    async fn containers(&self, labels: &[(&str, &str)]) -> Result<Vec<ContainerSummary>> {
        let options =
            ListContainersOptionsBuilder::default().all(true).filters(&self.filters(labels)).build();
        self.client.list_containers(Some(options)).await.map_err(unanswered)
    }

    async fn networks(&self, labels: &[(&str, &str)]) -> Result<Vec<Network>> {
        let options = ListNetworksOptionsBuilder::default().filters(&self.filters(labels)).build();
        self.client.list_networks(Some(options)).await.map_err(unanswered)
    }

    async fn disks(&self, labels: &[(&str, &str)]) -> Result<Vec<String>> {
        let options = ListVolumesOptionsBuilder::default().filters(&self.filters(labels)).build();
        let found = self.client.list_volumes(Some(options)).await.map_err(unanswered)?;
        Ok(found.volumes.unwrap_or_default().into_iter().map(|volume| volume.name).collect())
    }

    fn filters(&self, labels: &[(&str, &str)]) -> HashMap<String, Vec<String>> {
        let ours = (INSTALLATION, self.settings.installation.as_str());
        let labels = labels.iter().copied().chain([ours]).map(|(key, value)| format!("{key}={value}"));
        HashMap::from([("label".to_owned(), labels.collect())])
    }
}

fn state_of(container: &ContainerInspectResponse) -> MachineState {
    let Some(state) = &container.state else { return MachineState::Missing };

    match state.status {
        Some(ContainerStateStatusEnum::RUNNING) => MachineState::Running,
        Some(ContainerStateStatusEnum::CREATED) => MachineState::Starting { reason: None },
        _ if state.oom_killed == Some(true) => {
            MachineState::Ended { reason: "it ran out of memory".to_owned() }
        }
        _ => {
            let code = state.exit_code.unwrap_or_default();
            MachineState::Ended { reason: format!("it stopped with exit code {code}") }
        }
    }
}

fn place_of(labels: &Labels) -> Option<Place> {
    labels.get(PLACE)?.parse().ok()
}

fn place_of_summary(container: &ContainerSummary) -> Option<Place> {
    place_of(container.labels.as_ref()?)
}

fn joined(items: &[impl ToString]) -> String {
    let items: Vec<String> = items.iter().take(MOST_HOST_ENTRIES).map(ToString::to_string).collect();
    items.join(",")
}

fn is_missing(error: &DockerError) -> bool {
    matches!(error, DockerError::DockerResponseServerError { status_code: 404, .. })
}

fn unless_missing(outcome: Result<(), DockerError>) -> Result {
    match outcome {
        Err(error) if is_missing(&error) => Ok(()),
        outcome => outcome.map_err(unanswered),
    }
}

fn unanswered(error: DockerError) -> AdapterError {
    AdapterError::Failed(format!("Docker answered: {error}"))
}

fn unguarded(error: std::io::Error) -> AdapterError {
    AdapterError::Failed(format!("computers can't be kept away from this server: {error}"))
}
