use k8s_openapi::api::core::v1::{PersistentVolumeClaim, Pod, Secret};
use serde_json::{Value, json};
use tanuki::Result;
use tanuki::protocol::{COMPUTER_HOME, COMPUTER_PORT};

use crate::host::{Machine, Purpose};
use crate::settings::ComputersSettings;

pub const PURPOSE_LABEL: &str = "tanuki.computer";
pub const CODE: &str = "code";
const NETWORK_LABEL: &str = "tanuki.computer.network";
const USER: u32 = 1000;
const CODE_DEADLINE_SECONDS: u32 = 1800;
const LEAVING_SECONDS: u32 = 5;

pub fn pod(settings: &ComputersSettings, machine: &Machine, blocked: &str) -> Result<Pod> {
    let code = machine.purpose == Purpose::Code;
    let home = if code {
        json!({ "name": "home", "emptyDir": { "sizeLimit": "1Gi" } })
    } else {
        json!({ "name": "home", "persistentVolumeClaim": { "claimName": machine.name } })
    };
    let pull_secrets: Vec<Value> =
        settings.image_pull_secrets.iter().map(|name| json!({ "name": name })).collect();

    let container = json!({
        "name": "computer",
        "image": settings.chosen_image(),
        "ports": [{ "containerPort": COMPUTER_PORT }],
        "envFrom": [{ "secretRef": { "name": machine.name } }],
        "env": [
            { "name": "HOME", "value": COMPUTER_HOME },
            { "name": "TANUKI_COMPUTER_BLOCKED", "value": blocked },
            {
                "name": "TANUKI_COMPUTER_NODE_ADDRESSES",
                "valueFrom": { "fieldRef": { "fieldPath": "status.hostIPs" } },
            },
            {
                "name": "TANUKI_COMPUTER_ALLOW_OPEN_NETWORK",
                "value": settings.allow_open_network.to_string(),
            },
            {
                "name": "TANUKI_COMPUTER_BROWSER_IDLE_SECONDS",
                "value": settings.browser_idle_seconds.to_string(),
            },
            { "name": "TANUKI_COMPUTER_DISK_BYTES", "value": settings.disk_bytes().to_string() },
        ],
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

    Ok(serde_json::from_value(json!({
        "metadata": {
            "name": machine.name,
            "labels": labels(machine),
            "annotations": { "cluster-autoscaler.kubernetes.io/safe-to-evict": "false" },
        },
        "spec": {
            "restartPolicy": "Never",
            "hostname": "computer",
            "automountServiceAccountToken": false,
            "enableServiceLinks": false,
            "runtimeClassName": machine.choice.class,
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
    }))?)
}

pub fn disk(settings: &ComputersSettings, machine: &Machine) -> Result<PersistentVolumeClaim> {
    Ok(serde_json::from_value(json!({
        "metadata": { "name": machine.name, "labels": labels(machine) },
        "spec": {
            "accessModes": ["ReadWriteOnce"],
            "storageClassName": settings.storage_class,
            "resources": { "requests": { "storage": format!("{}Gi", settings.disk_gigabytes) } },
        },
    }))?)
}

pub fn secret(machine: &Machine) -> Result<Secret> {
    Ok(serde_json::from_value(json!({
        "metadata": { "name": machine.name, "labels": labels(machine) },
        "stringData": {
            "TANUKI_COMPUTER_TOKEN": machine.access.token,
            "TANUKI_COMPUTER_CERTIFICATE": machine.access.certificate,
            "TANUKI_COMPUTER_KEY": machine.access.key,
        },
    }))?)
}

fn labels(machine: &Machine) -> Value {
    let purpose = match machine.purpose {
        Purpose::Bot => "bot",
        Purpose::Code => CODE,
    };
    let network = if machine.offline { "offline" } else { "public" };

    json!({
        "app.kubernetes.io/part-of": "tanuki",
        PURPOSE_LABEL: purpose,
        NETWORK_LABEL: network,
    })
}
