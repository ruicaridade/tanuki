# Computers in Docker

`tanuki-docker` is an [adapter](../adapter/README.md) that runs each computer as a Docker container with a volume. The [Compose setup](../../deploy/compose/README.md) installs it.

It is one program with three jobs, each in a container of its own:

| Container | Job | Holds |
| --- | --- | --- |
| `computers` | Answers Core and starts, stops and deletes computers | Docker's socket. No other container has it |
| `gateway` | The only way from computers to the internet and from Core to a computer | The right to change its own network rules |
| `scout` | Writes down the server's addresses and open ports every five seconds | The server's network, to look at. No capability |

## What a computer is

- **A container** of user 1000 with no capabilities, no new privileges, a read-only root, Docker's default seccomp profile and limits on memory, processors, processes and `/tmp`.
- **A volume** at `/home/bot`. It survives until the bot's computer is reset.
- **A network of its own** with only the gateway on it. Docker gives it no way out and no address on the server.

Core can choose a name, whether it is for a bot or for workflow code, public or no network, a browser and the least isolation. The adapter decides everything else from its own settings and refuses a request with any other field. It touches only containers, networks and volumes with its own label. Someone who takes over Core gets no more than `MOST_COMPUTERS` ordinary computers.

## Network

A computer reaches public IPv4 addresses and DNS. The gateway closes the rest:

- Private ranges, `100.64.0.0/10`, link-local and metadata addresses, multicast, and all IPv6.
- Every address of the server, public ones included, whatever listens there. The scout reports them, and answers that come from the server itself are dropped even before it has noticed a new address.
- Other computers, Core, the workers, PostgreSQL and the adapter.

An `offline` computer reaches nothing, not even DNS.

The rules live inside the gateway's own network, so they don't depend on the server's firewall or change it. A gateway that starts lets nothing through until its rules are loaded, and closes everything when the scout has been silent for 30 seconds. Each computer also [checks for itself](../adapter/README.md#write-one) that these addresses are closed before it runs anything.

## Isolation

| Level | When | Counts as |
| --- | --- | --- |
| `gvisor` | Docker has the runtime `runsc` | sandbox |
| `container` | always | container |

The strongest one is used. A bot that asks for more than there is gets refused and the person is told. A plain container shares the server's kernel, so a hole in the kernel is a way out of it. To refuse plain containers, set `TANUKI_DOCKER_ISOLATION=gvisor`. There are no virtual machines here. Use the [Kubernetes adapter](../kubernetes/README.md) with Kata for those.

Docker without root is refused, because its networks can't hold these rules.

## Settings

With Compose, put these in `tanuki.env`. Each name starts with `TANUKI_DOCKER_`. The [settings of every adapter](../adapter/README.md#settings-of-every-adapter) come on top.

| Variable | Default | Meaning |
| --- | --- | --- |
| `MOST_COMPUTERS` | `4` | How many computers can exist at once, those for workflow code included |
| `MOST_DISKS` | `100` | How many volumes it keeps at most |
| `MEMORY_MEGABYTES` | `1536` | The memory of one computer, `/tmp` included. There is no swap |
| `CPUS` | `2` | Its processors, or all of them on a server that has fewer |
| `PROCESSES` | `1024` | Its processes and threads |
| `TEMPORARY_MEGABYTES` | `512` | The size of `/tmp` |
| `DISK_GIGABYTES` | `10` | The size of its disk, which the computer [enforces itself](../../plugins/infrastructure/computers/README.md#the-disk) |
| `ISOLATION` | `gvisor,container` | The levels to offer, strongest first |
| `BLOCKED_ADDRESSES` | none | More `name:port` pairs that each computer checks are closed |
| `BLOCKED_NETWORKS` | none | More networks to close, such as `203.0.113.0/24` |
| `SOCKET` | `/var/run/docker.sock` | Docker's socket on the server |

Compose sets the others: `INSTALLATION`, `IMAGE`, `LINK_IMAGE`, `GATEWAY` and `FACTS`.

`tanuki-docker remove` deletes every computer of an installation, and with `--disks` their volumes too.
