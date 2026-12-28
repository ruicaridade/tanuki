use k8s_openapi::api::core::v1::{PersistentVolumeClaim, Pod, Secret};
use serde_json::{Result, Value, json};
use tanuki_adapter::protocol::{
    COMPUTER_HOME, COMPUTER_PORT, MachineName, MachineNetwork, MachinePurpose, MachineStart,
};

use crate::isolation::Choice;
use crate::settings::Settings;

pub const PURPOSE_LABEL: &str = "tanuki.computer";
pub const CODE: &str = "code";
const NETWORK_LABEL: &str = "tanuki.computer.network";
const NODE_PORTS: &str = "22,443,6443,10250";
const NODE_PORTS_BESIDE_CHECK: &str = "22,443,6443";
const USER: u32 = 1000;
const CODE_DEADLINE_SECONDS: u32 = 1800;
const LEAVING_SECONDS: u32 = 5;

pub struct Planned<'a> {
    pub settings: &'a Settings,
    pub name: &'a MachineName,
    pub machine: &'a MachineStart,
    pub choice: &'a Choice,
    pub blocked: &'a str,
}

pub fn pod(planned: &Planned<'_>) -> Result<Pod> {
    let Planned { settings, name, machine, choice, blocked } = planned;
    let name: &str = name;
    let code = machine.purpose == MachinePurpose::Code;
    let home = if code {
        json!({ "name": "home", "emptyDir": { "sizeLimit": "1Gi" } })
    } else {
        json!({ "name": "home", "persistentVolumeClaim": { "claimName": name } })
    };
    let pull_secrets: Vec<Value> =
        settings.image_pull_secrets.iter().map(|secret| json!({ "name": secret })).collect();

    let check = choice.runtime.check();
    let ports = if check.is_some() { NODE_PORTS_BESIDE_CHECK } else { NODE_PORTS };

    let mut environment = vec![
        json!({ "name": "HOME", "value": COMPUTER_HOME }),
        json!({ "name": "TANUKI_COMPUTER_BLOCKED", "value": blocked }),
        json!({
            "name": "TANUKI_COMPUTER_HOST_ADDRESSES",
            "valueFrom": { "fieldRef": { "fieldPath": "status.hostIPs" } },
        }),
        json!({ "name": "TANUKI_COMPUTER_HOST_PORTS", "value": ports }),
        json!({ "name": "TANUKI_COMPUTER_HIDDEN", "value": "KUBERNETES_" }),
        json!({
            "name": "TANUKI_COMPUTER_ALLOW_OPEN_NETWORK",
            "value": settings.allow_open_network.to_string(),
        }),
        json!({ "name": "TANUKI_COMPUTER_DISK_BYTES", "value": settings.disk_bytes().to_string() }),
    ];
    environment.extend(check.map(|check| {
        let check = format!("hosts=$(TANUKI_COMPUTER_HOST_ADDRESSES)\n{}", check.replace('$', "$$"));
        json!({ "name": "TANUKI_COMPUTER_CHECK", "value": check })
    }));
    environment.extend(machine.browser.map(|browser| {
        json!({
            "name": "TANUKI_COMPUTER_BROWSER_IDLE_SECONDS",
            "value": browser.idle_seconds.to_string(),
        })
    }));

    let container = json!({
        "name": "computer",
        "image": settings.image(machine.browser.is_some()),
        "ports": [{ "containerPort": COMPUTER_PORT }],
        "envFrom": [{ "secretRef": { "name": name } }],
        "env": environment,
        "resources": {
            "requests": { "cpu": settings.cpu_request, "memory": settings.memory_request },
            "limits": { "cpu": settings.cpu, "memory": settings.memory, "ephemeral-storage": "8Gi" },
        },
        "securityContext": {
            "allowPrivilegeEscalation": false,
            "capabilities": { "drop": ["ALL"] },
            "readOnlyRootFilesystem": true,
        },
        "volumeMounts": [
            { "name": "home", "mountPath": COMPUTER_HOME },
            { "name": "temporary", "mountPath": "/tmp" },
            { "name": "memory", "mountPath": "/dev/shm" },
        ],
    });

    serde_json::from_value(json!({
        "metadata": {
            "name": name,
            "labels": labels(machine),
            "annotations": { "cluster-autoscaler.kubernetes.io/safe-to-evict": "false" },
        },
        "spec": {
            "restartPolicy": "Never",
            "hostname": "computer",
            "automountServiceAccountToken": false,
            "enableServiceLinks": false,
            "runtimeClassName": choice.class,
            "terminationGracePeriodSeconds": LEAVING_SECONDS,
            "activeDeadlineSeconds": code.then_some(CODE_DEADLINE_SECONDS),
            "nodeSelector": settings.node_selector,
            "tolerations": settings.tolerations,
            "imagePullSecrets": pull_secrets,
            "securityContext": {
                "runAsNonRoot": true,
                "runAsUser": USER,
                "runAsGroup": USER,
                "fsGroup": USER,
                "fsGroupChangePolicy": "OnRootMismatch",
                "seccompProfile": { "type": "RuntimeDefault" },
            },
            "containers": [container],
            "volumes": [
                home,
                { "name": "temporary", "emptyDir": { "sizeLimit": "4Gi" } },
                { "name": "memory", "emptyDir": { "medium": "Memory", "sizeLimit": "512Mi" } },
            ],
        },
    }))
}

pub fn disk(planned: &Planned<'_>) -> Result<PersistentVolumeClaim> {
    let Planned { settings, name, machine, .. } = planned;

    serde_json::from_value(json!({
        "metadata": { "name": &***name, "labels": labels(machine) },
        "spec": {
            "accessModes": ["ReadWriteOnce"],
            "storageClassName": settings.storage_class,
            "resources": { "requests": { "storage": format!("{}Gi", settings.disk_gigabytes) } },
        },
    }))
}

pub fn secret(planned: &Planned<'_>) -> Result<Secret> {
    let Planned { name, machine, .. } = planned;

    serde_json::from_value(json!({
        "metadata": { "name": &***name, "labels": labels(machine) },
        "stringData": {
            "TANUKI_COMPUTER_TOKEN": machine.access.token,
            "TANUKI_COMPUTER_CERTIFICATE": machine.access.certificate,
            "TANUKI_COMPUTER_KEY": machine.access.key,
        },
    }))
}

fn labels(machine: &MachineStart) -> Value {
    let purpose = match machine.purpose {
        MachinePurpose::Bot => "bot",
        MachinePurpose::Code => CODE,
    };
    let network = match machine.network {
        MachineNetwork::Public => "public",
        MachineNetwork::Offline => "offline",
    };

    json!({
        "app.kubernetes.io/part-of": "tanuki",
        PURPOSE_LABEL: purpose,
        NETWORK_LABEL: network,
    })
}
