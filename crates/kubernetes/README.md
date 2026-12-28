# Computers in Kubernetes

`tanuki-kubernetes` is an [adapter](../adapter/README.md) that runs each computer as a pod with a persistent disk. The [chart](../../deploy/helm/tanuki/README.md#computers) installs it as a Deployment of its own with its own service account. Core's pod has no access to the Kubernetes API.

It creates and deletes pods, disks and Secrets in one namespace, and only those with its label. It can't read a Secret or run a command in a pod.

## Settings

The chart sets these from its `computers` values. Each name starts with `TANUKI_KUBERNETES_`. The [settings of every adapter](../adapter/README.md#settings-of-every-adapter) come on top.

| Variable | Default | Meaning |
| --- | --- | --- |
| `IMAGE` | required | The computer's image, `ghcr.io/ruicaridade/tanuki-computer` or your own build. A computer without a browser runs the one whose name ends in `-slim`: `registry.example/computer:1` becomes `registry.example/computer-slim:1` |
| `NAMESPACE` | `tanuki-computers` | Where the pods live. Use a namespace that holds nothing else |
| `ISOLATION` | `nitro,kata,gvisor,container` | The levels to offer, strongest first |
| `CPU`, `CPU_REQUEST` | `2`, `100m` | Processor limit and request |
| `MEMORY`, `MEMORY_REQUEST` | `2Gi`, `512Mi` | Memory limit and request |
| `DISK_GIGABYTES` | `10` | The size of the disk |
| `STORAGE_CLASS` | the cluster's default | The disk's storage class |
| `IMAGE_PULL_SECRETS` | none | Names, separated by commas |
| `NODE_SELECTOR`, `TOLERATIONS` | none | JSON, as in a pod |
| `BLOCKED_ADDRESSES` | none | Extra `address:port` or `name:port` pairs that a computer must not reach |
| `ALLOW_OPEN_NETWORK` | `false` | Start computers even where the network check fails |

## Isolation

The adapter looks at the cluster's RuntimeClasses each time it is asked and offers the levels it finds.

| Level | RuntimeClasses it knows | Counts as |
| --- | --- | --- |
| `nitro` | `isolated-sandbox` | virtual machine |
| `kata` | `kata`, `kata-qemu`, `kata-clh`, `kata-fc`, `kata-containers` | virtual machine |
| `gvisor` | `gvisor`, `runsc` | sandbox |
| `container` | none needed | container |

Name another class with `kata=my-class`. Leave a level out to refuse it: with `nitro,kata` no bot ever runs in a plain container.

## Network

The chart's network policies close everything but DNS and public addresses, and let only the adapter connect to a computer. Before it runs anything, a computer tries the Kubernetes API, the cloud's metadata address, Core, the adapter and the node it runs on, whose addresses come from Kubernetes. If one of the node's addresses is public, exclude it with [`computers.egressExcept`](../../deploy/helm/tanuki/README.md#network).

EKS leaves two of these open in a Nitro sandbox, whatever the policies say, so [`nitro_check.sh`](src/nitro_check.sh) looks closer before the computer starts:

- The sandbox has a metadata service of its own. It must know no instance, role, credentials or user data.
- A pod can always reach the kubelet of its own node. It must refuse a request without credentials.

An `offline` computer gets no network at all.
