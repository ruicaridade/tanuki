# Computers

`computers` gives every bot its own computer: a Kubernetes pod with a disk that outlives it. A bot keeps its files, tools and logins there, and all its conversations share them. Whoever may use a bot can reach what other people left on its computer, so make a private bot for private work.

The [chart](../../../charts/tanuki/README.md#computers) enables what the plugin needs. It also needs `TANUKI_SECRET_KEY`, which seals each computer's token and the bots' logins.

## Life of a computer

| Moment | What happens |
| --- | --- |
| A bot runs its first command | The pod starts. A turn on Claude Code or Codex starts it at once, because those run inside it |
| Another turn needs it | It is ready. Several turns can use it at the same time |
| Nobody has used it for `TANUKI_COMPUTERS_IDLE_SECONDS` | The pod is deleted. The disk stays |
| A command runs in the background | The computer stays awake for up to `TANUKI_COMPUTERS_BACKGROUND_SECONDS` after its last use |
| Too many computers are awake | One that nobody uses goes to sleep. If all are busy, the turn waits and the person is told |
| Tanuki brings a new image | Computers move to it when no turn uses them |
| The bot is deleted | The pod, the disk and the logins go too |

Programs don't survive sleep, and neither does `/tmp`. Files in the home folder do.

Tools in Core that take or write a file, such as `send_message` with an attachment, reach only the home folder and `/tmp`. A link that leads elsewhere is refused, and so is a link with an absolute target.

A bot's owner can restart or reset its computer on the bot's Computer tab. Both stop whatever runs there. A reset also deletes the disk. Admins see every computer, its isolation and its disk on the Computers page.

## Settings

The chart sets these from its `computers` values. Each name starts with `TANUKI_COMPUTERS_`.

| Variable | Default | Meaning |
| --- | --- | --- |
| `IMAGE` | required | The computer's image, built from the `computer` target of [`images/Dockerfile`](../../../images/Dockerfile) |
| `NAMESPACE` | `tanuki-computers` | Where the pods live. Use a namespace that holds nothing else |
| `ISOLATION` | `nitro,kata,gvisor,container` | The levels to try, strongest first |
| `AWAKE_LIMIT` | `4` | How many computers can be awake at once |
| `IDLE_SECONDS` | `900` | How long an unused computer stays awake |
| `BACKGROUND_SECONDS` | `21600` | How long background commands keep an unused computer awake |
| `START_SECONDS` | `240` | How long a computer may take to start before the turn fails |
| `CPU`, `CPU_REQUEST` | `2`, `100m` | Processor limit and request |
| `MEMORY`, `MEMORY_REQUEST` | `2Gi`, `512Mi` | Memory limit and request |
| `DISK_GIGABYTES` | `10` | The size of the disk |
| `STORAGE_CLASS` | the cluster's default | The disk's storage class |
| `IMAGE_PULL_SECRETS` | none | Names, separated by commas |
| `NODE_SELECTOR`, `TOLERATIONS` | none | JSON, as in a pod |
| `BLOCKED_ADDRESSES` | none | Extra `address:port` pairs that a computer must not reach |
| `ALLOW_OPEN_NETWORK` | `false` | Start computers even where the network check fails |

## Isolation

The plugin looks at the cluster's RuntimeClasses before each start and takes the first level it finds.

| Level | RuntimeClasses it knows | Counts as |
| --- | --- | --- |
| `nitro` | `isolated-sandbox` | virtual machine |
| `kata` | `kata`, `kata-qemu`, `kata-clh`, `kata-fc`, `kata-containers` | virtual machine |
| `gvisor` | `gvisor`, `runsc` | sandbox |
| `container` | none needed | container |

Name another class with `kata=my-class`. Leave a level out to refuse it: with `nitro,kata` no bot ever runs in a plain container.

A bot's profile can ask for a sandbox or a virtual machine. If the cluster has none, the bot's turn is refused and the person is told why. The Computers page lists these bots, shows the level in use and warns when it is a plain container, which shares the node's kernel.

## What a computer can reach

- It runs as user 1000, without root, capabilities, a service account token or cloud credentials. Its root filesystem is read-only.
- It can open connections to DNS and to public addresses. Only Core can connect to it, on one port, with a certificate and a token that are new at each start.
- Before it runs anything, the program inside tries the Kubernetes API, the cloud's metadata address, Core and the node it runs on. The chart's `blockedAddresses` adds more. It keeps trying until the network policy blocks them all. If one still answers after `START_SECONDS`, the start fails with that reason.
- The addresses of the node come from Kubernetes, IPv4 and IPv6. If one is public, exclude it from the open addresses with [`computers.egressExcept`](../../../charts/tanuki/README.md#network).
- A bot whose profile says offline gets no network at all.

Everything on a computer is untrusted. Core only sends requests to it, limits the size of every answer and gives it no address or token of Tanuki's own.

### The disk

Some storage, such as k3s's `local-path`, doesn't enforce the size of a volume. The program inside then measures the home folder itself. When it is nearly full, it stops background commands and starts no new ones. When it is over the limit, it stops every command that keeps writing, and new commands can't write a file larger than 16 MB. A fast writer can go past the limit for a few seconds first, so leave free space on the node.

The person who last used a full computer is told. The bot can still run commands that delete files, and a reset empties the disk.

## Commands

Core connects to a small program in the pod, `tanuki-computer`, over TLS. Compared with `kubectl exec`, this needs no right to run commands in pods, survives a restart of Core without losing output, and gives long commands a log, a time limit and an end that anyone can ask for later.

`tanuki-computer` runs as the pod's first process and restarts its server if that crashes. Commands belong to a turn or to the background. When a turn ends, its commands are stopped and background ones stay. Output goes to files under `/tmp/tanuki/logs`, which a bot can read for six hours.

## Claude Code and Codex

Both run inside the bot's own computer, and the owner signs in on the Computer tab:

- **Claude Code** takes the token that `claude setup-token` prints. Core seals it and passes it to the Claude Code process when it starts one.
- **Codex** shows a code to enter in the browser. Its login is written by Codex to `~/.codex/auth.json` and never leaves the disk. Core only remembers that it exists. Signing out in the dashboard makes Core forget it, and a reset deletes it.

This is the one exception to the rule that credentials stay in Core. A bot can read the login on its own computer and could reveal it, so use these runtimes for personal bots and share them with nobody you wouldn't give the account to. A login is never sent to another bot's computer.

Tanuki's tools reach these programs through a socket in the computer. Core answers the calls over the connection it opened, so no Tanuki token is ever on the computer. While such a turn runs, any process that Claude Code or Codex started can call that turn's tools, with the same checks as the bot itself. Two turns of one bot run as the same user and aren't protected from each other.

Two Codex turns on one computer share its login. Codex renews it by itself, and two renewals at the same moment could sign it out. Sign in again if that happens.

Updates are installed at most once a day, before the computer goes to sleep. A version that doesn't start is dropped and the old one stays.

## Workflow code

A code step in a workflow runs in a new pod with no network and an empty disk, which is deleted afterwards. These pods don't count towards `AWAKE_LIMIT`.

## Another host

[`host.rs`](src/host.rs) describes what the plugin needs from wherever computers run: `choices`, `start`, `state`, `stop`, `erase` and `clean`. [`kubernetes`](src/kubernetes) is the only implementation. The tests bring one that runs the program as a local process.
