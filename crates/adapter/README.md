# Computer adapters

An adapter runs the [computers](../../plugins/infrastructure/computers/README.md) of Tanuki's bots somewhere: in a cluster, on a server, at a cloud service. It is a program of its own. Core knows only its address and token, never what is behind it, so an adapter can run on another machine and in another network than Core.

| Adapter | Runs computers as |
| --- | --- |
| [`docker`](../docker/README.md) | Containers on one Linux server |
| [`kubernetes`](../kubernetes/README.md) | Pods |

One installation uses one adapter. Which one is only a setting of the [`computers` plugin](../../plugins/infrastructure/computers/README.md#settings).

## What each side decides

| Core | Adapter |
| --- | --- |
| Which bot has a computer and when it wakes and sleeps | Which image it runs |
| Whether it may use the network, and whether it has a browser | Its processors, memory, disk size, user, mounts and network rules |
| The least isolation the bot accepts | Which isolation there is, and the truth about it |
| The computer's token and certificate, new at each start | How many there can be at once |

Core trusts an adapter to tell the truth about isolation. An adapter trusts Core with nothing but the choices on the left. Someone who takes over Core must get no more from the adapter than a limited number of ordinary computers.

## Write one

In Rust, depend on `tanuki-adapter`, implement its `Adapter` trait and pass it to `serve`. That crate brings the server, the token check, TLS, strict parsing, limits, the version check and the [passage](#the-passage) to computers. The [Kubernetes adapter](../kubernetes/src) is the example to copy.

```rust
#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    log_to_stderr();
    serve(ServingSettings::from_environment()?, Arc::new(MyHost::connect().await?)).await
}
```

| Method | What it does |
| --- | --- |
| `isolation` | The levels there are now, strongest first, each `container`, `sandbox` or `vm` with a name for people, such as `gVisor` |
| `revision` | Names what a computer started now would run, usually the image. A computer started with another revision is replaced once nobody uses it |
| `start` | Starts the computer with exactly the isolation asked for, or fails with `NotOffered`. Never weaker. Returns without waiting until it runs |
| `state` | `Missing`, `Starting` with an optional reason, `Running`, or `Ended` with a reason a person can read |
| `connect` | A byte stream to port 7436 of this computer |
| `stop` | Removes the computer and keeps its disk. Succeeds when there is nothing to stop |
| `erase` | Deletes the disk for good. Core stops the computer first |
| `clean` | Runs every minute. Removes leftovers, such as computers for workflow code older than 30 minutes |

A computer has to get this from an adapter:

- The image built from the `computer` or `computer-slim` target of [`deploy/docker/Dockerfile`](../../deploy/docker/Dockerfile), depending on whether a browser is wanted. Its own program is the entry point.
- User 1000 without capabilities or new privileges, a read-only root, and limits on processors, memory and processes.
- A writable `/home/bot` that survives `stop` for a bot, and an empty one for `code`. A writable `/tmp` with a limit, and a `/dev/shm` for the browser.
- A network that reaches public addresses and DNS, and no private address, no metadata service, nothing of the machine it runs on, no other computer, not Core and not the adapter. An `offline` computer reaches nothing.
- Incoming connections only from the adapter, on port 7436.
- These variables:

| Variable | Meaning |
| --- | --- |
| `TANUKI_COMPUTER_TOKEN`, `_CERTIFICATE`, `_KEY` | From the start request, unchanged. Don't log or keep them |
| `TANUKI_COMPUTER_BLOCKED` | `address:port` pairs that must not answer, separated by commas |
| `TANUKI_COMPUTER_CHECK` | A Bash script for what an address and port can't tell. It has to succeed too, and prints what is still open when it fails |
| `TANUKI_COMPUTER_HOST_ADDRESSES`, `_HOST_PORTS` | Addresses of the machine and ports to try on each of them |
| `TANUKI_COMPUTER_DISK_BYTES` | The size of the disk, which the computer enforces where the storage doesn't |
| `TANUKI_COMPUTER_BROWSER_IDLE_SECONDS` | From the start request, when it asks for a browser |
| `TANUKI_COMPUTER_HIDDEN` | Prefixes of variables that commands must not see |
| `TANUKI_COMPUTER_ALLOW_OPEN_NETWORK` | `true` runs commands even when a blocked address answers |

The computer runs nothing until every address it was told to try is closed. List what matters there, such as the platform's own API, so a mistake in the network rules stops the start instead of going unnoticed.

Touch only what the adapter made itself, for example by looking for its own label. Names are lowercase letters, digits and dashes, up to 63 characters.

## The protocol

HTTP with JSON on port 7437, with `Authorization: Bearer <token>`. An adapter in another language can implement it directly. The types are in [`crates/protocol/src/adapter.rs`](../protocol/src/adapter.rs), and unknown fields are refused on both sides.

| Request | Answer |
| --- | --- |
| `GET /livez` | 200 without a token |
| `GET /v1/offer?browser=<bool>` | `{"isolation": [{"level": "sandbox", "name": "gVisor"}], "revision": "..."}` |
| `PUT /v1/machines/<name>` | 204. The body holds `purpose` (`bot` or `code`), `isolation`, `network` (`public` or `offline`), `browser` (`{"idle_seconds": 120}` or `null`) and `access` (`token`, `certificate`, `key`) |
| `GET /v1/machines/<name>` | `{"state": "missing"}`, `starting`, `running` or `ended`, the last with a `reason` |
| `DELETE /v1/machines/<name>` | 204 |
| `DELETE /v1/machines/<name>/disk` | 204 |
| `GET /v1/machines/<name>/connection` | A WebSocket, see below |

A refusal is `{"problem": "...", "reason": "..."}`, where the problem is one of `unauthorized`, `wrong_version`, `invalid`, `not_running`, `not_offered`, `too_many` and `failed`. People read the reason. A path of another version gets `wrong_version`.

### The passage

Core never connects to a computer itself. It opens a WebSocket to the adapter, which carries bytes to that one computer in binary messages of at most 64 KiB, and nothing else. Core speaks TLS through it and accepts only the certificate it made for that start. The adapter doesn't see what passes, can't change it, and doesn't need the computer's token.

`tanuki-adapter` allows 128 passages at once and 16 for each computer, closes one that carries nothing for five minutes, and reads no faster than the other side takes. While somebody watches a browser, Core sends something every 30 seconds, so a still page doesn't end the view.

## Settings of every adapter

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_ADAPTER_TOKEN` | required | At least 32 characters, the same as `TANUKI_COMPUTERS_ADAPTER_TOKEN` in Core |
| `TANUKI_ADAPTER_ADDRESS` | `[::]:7437` | Where it listens |
| `TANUKI_ADAPTER_CERTIFICATE`, `TANUKI_ADAPTER_KEY` | none | PEM. With both, it serves HTTPS |
| `TANUKI_ADAPTER_ALLOW_HTTP` | `false` | Serve plain HTTP on an address that isn't loopback |

Plain HTTP shows the token to whoever is on the way. Allow it only on a private container network that holds nothing but Core and the adapter, or behind a proxy on the same machine.

## Core and computers on different machines

Computers often need more memory than Core, or a machine that may be switched off. Run the adapter there and give Core its address:

```
Core ──HTTPS──▶ proxy on the other machine ──▶ adapter ──▶ computers
```

With Docker there, [the installer](../../deploy/compose/README.md#on-another-machine) does all of this. By hand:

1. Put something in front of the adapter that ends HTTPS for a name you own, such as Caddy. It has to pass WebSockets through and must not close them within five minutes. For Caddy this is the whole configuration:

   ```
   computers.example.com {
     reverse_proxy 127.0.0.1:7437
   }
   ```

   Let only Core's address through the firewall to that port if you can. A port that Docker publishes isn't covered by `ufw` or `firewalld`: see [what works](../../deploy/compose/README.md#close-the-port-to-everyone-else). Instead of a proxy, the adapter can serve HTTPS itself with `TANUKI_ADAPTER_CERTIFICATE` and `TANUKI_ADAPTER_KEY`. For a certificate that no public authority signed, give Core the same certificate in `TANUKI_COMPUTERS_ADAPTER_CERTIFICATE`.
2. Set `TANUKI_COMPUTERS_ADAPTER_URL=https://computers.example.com` and the same token in Core.

A private network between the machines, such as WireGuard, works too. Computers themselves are never reachable from outside, and they can't reach the adapter.

While the other machine is off, bots still answer. A bot that needs its computer tells the person in the conversation why it can't use it. When the machine is back, a computer that kept running is used again, and one that stopped starts with its disk.
