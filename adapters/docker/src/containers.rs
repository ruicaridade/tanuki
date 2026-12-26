use std::collections::HashMap;
use std::net::Ipv4Addr;

use bollard::models::{
    ContainerCreateBody, EndpointIpamConfig, EndpointSettings, HostConfig, HostConfigLogConfig, Ipam,
    IpamConfig, Mount, MountType, NetworkConnectRequest, NetworkCreateRequest, NetworkingConfig,
    VolumeCreateRequest,
};
use tanuki_adapter::protocol::{COMPUTER_HOME, MachineName, MachinePurpose, MachineStart};

use crate::isolation::Isolation;
use crate::place::Place;
use crate::settings::Settings;

pub const INSTALLATION: &str = "tanuki.installation";
pub const MACHINE: &str = "tanuki.machine";
pub const PURPOSE: &str = "tanuki.purpose";
pub const ROLE: &str = "tanuki.role";
pub const PLACE: &str = "tanuki.place";
pub const COMPUTER: &str = "computer";
pub const LINK: &str = "link";
pub const CODE: &str = "code";

const USER: &str = "1000:1000";
const SHARED_MEMORY: i64 = 256 << 20;
const LINK_MEMORY: i64 = 32 << 20;
const FIRST_TO_GO: i64 = 500;
const CODE_HOME_MEGABYTES: u32 = 512;

pub struct Planned<'a> {
    pub settings: &'a Settings,
    pub name: &'a MachineName,
    pub machine: &'a MachineStart,
    pub isolation: &'a Isolation,
    pub processors: f64,
    pub place: Place,
    pub blocked: &'a str,
    pub host_addresses: &'a str,
    pub host_ports: &'a str,
}

impl Planned<'_> {
    pub fn full_name(&self) -> String {
        full_name(self.settings, self.name)
    }

    pub fn link_name(&self) -> String {
        format!("{}-link", self.full_name())
    }

    pub fn network(&self) -> NetworkCreateRequest {
        NetworkCreateRequest {
            name: self.full_name(),
            driver: Some("macvlan".to_owned()),
            internal: Some(true),
            enable_ipv6: Some(false),
            ipam: Some(Ipam {
                config: Some(vec![IpamConfig {
                    subnet: Some(self.place.subnet()),
                    gateway: Some(self.place.way_out().to_string()),
                    ..IpamConfig::default()
                }]),
                ..Ipam::default()
            }),
            labels: Some(self.labels(LINK)),
            ..NetworkCreateRequest::default()
        }
    }

    pub fn disk(&self) -> VolumeCreateRequest {
        VolumeCreateRequest {
            name: Some(self.full_name()),
            labels: Some(labels(self.settings, self.name)),
            ..VolumeCreateRequest::default()
        }
    }

    pub fn link(&self) -> ContainerCreateBody {
        let endpoint = endpoint(self.place.computer());

        ContainerCreateBody {
            hostname: Some("computer".to_owned()),
            image: Some(self.settings.link_image.clone()),
            entrypoint: Some(vec!["tanuki-docker".to_owned()]),
            cmd: Some(vec!["link".to_owned(), self.place.to_string()]),
            user: Some("0:0".to_owned()),
            labels: Some(self.labels(LINK)),
            host_config: Some(HostConfig {
                network_mode: Some(self.full_name()),
                cap_add: Some(vec!["NET_ADMIN".to_owned()]),
                sysctls: Some(HashMap::from([
                    ("net.ipv6.conf.all.disable_ipv6".to_owned(), "1".to_owned()),
                    ("net.ipv6.conf.default.disable_ipv6".to_owned(), "1".to_owned()),
                ])),
                memory: Some(LINK_MEMORY),
                memory_swap: Some(LINK_MEMORY),
                pids_limit: Some(32),
                ..self.confined()
            }),
            networking_config: Some(NetworkingConfig {
                endpoints_config: Some(HashMap::from([(self.full_name(), endpoint)])),
            }),
            ..ContainerCreateBody::default()
        }
    }

    pub fn computer(&self, link: &str) -> ContainerCreateBody {
        let settings = self.settings;
        let temporary = format!("rw,nosuid,nodev,size={}m,mode=1777", settings.temporary_megabytes);
        let mut temporaries = HashMap::from([("/tmp".to_owned(), temporary)]);
        let mut mounts = Vec::new();

        match self.machine.purpose {
            MachinePurpose::Bot => mounts.push(Mount {
                target: Some(COMPUTER_HOME.to_owned()),
                source: Some(self.full_name()),
                typ: Some(MountType::VOLUME),
                ..Mount::default()
            }),
            MachinePurpose::Code => {
                let home = format!("rw,nosuid,nodev,size={CODE_HOME_MEGABYTES}m,uid=1000,gid=1000,mode=0755");
                temporaries.insert(COMPUTER_HOME.to_owned(), home);
            }
        }

        ContainerCreateBody {
            image: Some(settings.image(self.machine.browser.is_some())),
            user: Some(USER.to_owned()),
            env: Some(self.environment()),
            labels: Some(self.labels(COMPUTER)),
            host_config: Some(HostConfig {
                network_mode: Some(format!("container:{link}")),
                runtime: self.isolation.runtime().map(ToOwned::to_owned),
                readonly_rootfs: Some(true),
                memory: Some(settings.memory_bytes()),
                memory_swap: Some(settings.memory_bytes()),
                nano_cpus: Some((self.processors * 1e9) as i64),
                pids_limit: Some(i64::from(settings.processes.get())),
                shm_size: Some(SHARED_MEMORY),
                tmpfs: Some(temporaries),
                mounts: Some(mounts),
                ..self.confined()
            }),
            ..ContainerCreateBody::default()
        }
    }

    fn confined(&self) -> HostConfig {
        HostConfig {
            privileged: Some(false),
            cap_drop: Some(vec!["ALL".to_owned()]),
            security_opt: Some(vec!["no-new-privileges:true".to_owned(), "seccomp=builtin".to_owned()]),
            oom_score_adj: Some(FIRST_TO_GO),
            log_config: Some(HostConfigLogConfig {
                typ: Some("json-file".to_owned()),
                config: Some(HashMap::from([
                    ("max-size".to_owned(), "1m".to_owned()),
                    ("max-file".to_owned(), "1".to_owned()),
                ])),
            }),
            ..HostConfig::default()
        }
    }

    fn environment(&self) -> Vec<String> {
        let access = &self.machine.access;
        let mut environment = vec![
            format!("HOME={COMPUTER_HOME}"),
            format!("TANUKI_COMPUTER_TOKEN={}", access.token),
            format!("TANUKI_COMPUTER_CERTIFICATE={}", access.certificate),
            format!("TANUKI_COMPUTER_KEY={}", access.key),
            format!("TANUKI_COMPUTER_BLOCKED={}", self.blocked),
            format!("TANUKI_COMPUTER_HOST_ADDRESSES={}", self.host_addresses),
            format!("TANUKI_COMPUTER_HOST_PORTS={}", self.host_ports),
            format!("TANUKI_COMPUTER_DISK_BYTES={}", self.settings.disk_bytes()),
        ];
        environment.extend(
            self.machine
                .browser
                .map(|browser| format!("TANUKI_COMPUTER_BROWSER_IDLE_SECONDS={}", browser.idle_seconds)),
        );
        environment
    }

    fn labels(&self, role: &str) -> HashMap<String, String> {
        let purpose = match self.machine.purpose {
            MachinePurpose::Bot => "bot",
            MachinePurpose::Code => CODE,
        };
        let mut all = labels(self.settings, self.name);
        all.extend(
            [(ROLE, role.to_owned()), (PURPOSE, purpose.to_owned()), (PLACE, self.place.to_string())]
                .map(|(key, value)| (key.to_owned(), value)),
        );
        all
    }
}

pub fn full_name(settings: &Settings, name: &MachineName) -> String {
    format!("{}-{name}", settings.installation)
}

pub fn joining(settings: &Settings, place: Place) -> NetworkConnectRequest {
    NetworkConnectRequest {
        container: settings.gateway.clone(),
        endpoint_config: Some(EndpointSettings {
            mac_address: Some(place.gateway_hardware()),
            ..endpoint(place.gateway())
        }),
    }
}

fn endpoint(address: Ipv4Addr) -> EndpointSettings {
    EndpointSettings {
        ipam_config: Some(EndpointIpamConfig {
            ipv4_address: Some(address.to_string()),
            ..EndpointIpamConfig::default()
        }),
        ..EndpointSettings::default()
    }
}

fn labels(settings: &Settings, name: &MachineName) -> HashMap<String, String> {
    HashMap::from([
        (INSTALLATION.to_owned(), settings.installation.clone()),
        (MACHINE.to_owned(), name.to_string()),
    ])
}
