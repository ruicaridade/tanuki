# Tanuki with Docker

This runs a whole Tanuki on one Linux server or laptop: Core, its PostgreSQL, the workers, a sign-in, a proxy that gets the certificate, and the [computers](../plugins/infrastructure/computers/README.md) of bots. It needs Docker and nothing else. For a cluster, use the [chart](../charts/tanuki/README.md).

[Install](#install) · [Your folder](#your-folder) · [Workers](#workers) · [The way in](#the-way-in) · [Computers](#computers) · [Upgrade](#upgrade) · [Back up and restore](#back-up-and-restore) · [Remove](#remove) · [Memory and disk](#memory-and-disk) · [Move from k3s](#move-from-k3s)

## Install

You need Docker 28 or newer with Compose 2.30 or newer, running with root, on x64 or ARM64. If Docker is missing, the installer says so and changes nothing.

### On a server

Point a hostname to the server first, and leave ports 80 and 443 free:

```sh
curl -fsSL https://github.com/ruicaridade/tanuki/releases/latest/download/install | bash
```

It asks for the administrator's email address and the hostname, lists what it will do and waits for your answer. To run it unattended:

```sh
./install --email ada@example.com --address bots.example.com --yes
```

If a proxy of your own already uses these ports, add [`--behind-proxy`](#behind-your-own-proxy).

### On a laptop

`./install --local` answers on `http://localhost:7434`, only to your own machine. Choose another port with `--port`. It is made for Linux and should work with Docker Desktop on macOS, where we haven't tested it.

### What it does

- **Creates containers, networks and volumes** whose names start with `tanuki`, or with what you give in `--name`. It leaves Docker's settings, your firewall and your other containers alone.
- **Keeps your settings in `~/tanuki`** and its own files, with the generated secrets, in `~/.tanuki/tanuki`. Only you can read the second.
- **Opens only the proxy.** PostgreSQL, Core and everything else have no port on the machine. The proxy passes on the dashboard and the sign-in, and nothing else until you [add it](#the-way-in).
- **Creates a password** for the administrator. `~/.tanuki/tanuki/tanuki password` shows it.

The images come from `ghcr.io/ruicaridade` in the version you install. `--registry` names a mirror, which has to hold `tanuki`, `tanuki-worker`, `tanuki-docker` and `tanuki-computer-slim`, or `tanuki-computer` when the browser is on. `./install --help` lists every option, and you can [check the script first](../charts/tanuki/README.md#check-the-script-first).

## Look after it

`~/.tanuki/tanuki/tanuki` manages the installation:

| Command | What it does |
| --- | --- |
| `tanuki apply` | Reads [your folder](#your-folder) again and restarts what changed |
| `tanuki password` | Shows who can sign in, with their passwords |
| `tanuki build` | Builds images with [plugins of your own](../examples/folder/README.md#plugins-and-model-providers) |
| `tanuki backup`, `tanuki restore <folder>` | [Saves and goes back](#back-up-and-restore) |
| `tanuki remove` | [Removes it](#remove) |

Everything else goes to `docker compose` with the right files, such as `tanuki ps` or `tanuki logs --follow tanuki`. Don't change the files beside it, because an upgrade replaces them.

## Your folder

`~/tanuki`, or what you give in `--folder`, is yours. Upgrades never replace anything in it, and `.gitignore` keeps the secrets out, so you can keep it in a Git repository of your own.

| File | Holds |
| --- | --- |
| `tanuki.env` | Settings of Core and its plugins, one `NAME=value` on each line |
| `secrets.env` | The same, for secrets |
| `workers/<name>.env` | One [worker](#workers) for each file, with secrets in `workers/<name>.secrets.env` |
| `skills/<name>/`, `mcp.json` | [Skills for every bot and third-party MCP servers](../examples/folder/README.md#skills-and-mcp-servers) |
| `plugins/<name>/` | [Plugins and model providers](../examples/folder/README.md#plugins-and-model-providers) that you wrote in Rust |
| `compose.yaml` | Optional. Merged over the shipped [Compose files](.), for anything else |

Run `tanuki apply` after a change. It first checks the settings, skills and servers, and restarts nothing when something is wrong with them. Put a value with a `$` in single quotes. These settings matter most:

| Setting | Meaning |
| --- | --- |
| `TANUKI_PUBLIC_URL` | The address people use |
| `TANUKI_ADMIN_EMAILS` | Administrators, separated by commas. Each gets a password |
| `TANUKI_SIGN_IN_EMAILS` | Other people who get a password |
| `TANUKI_MORE_PLUGINS` | Plugins to enable besides the [default ones](defaults.env), separated by commas, such as `slack,notes` |
| `TANUKI_PLUGINS` | Every plugin to enable. It replaces the default list |
| `TANUKI_PUBLIC_PATHS` | [More paths](#the-way-in) to publish |
| `TANUKI_COMPUTERS_BROWSER` | `true` gives bots a browser |
| `TANUKI_COMPUTERS_AWAKE_LIMIT` | How many computers can be awake at once |
| `TANUKI_MEMORY_LIMIT`, `TANUKI_WORKER_MEMORY_LIMIT` | The limits of Core, `512m`, and of each worker, `768m` |

The settings of a plugin are in its README, and those of [Core](../crates/core/README.md) and [computers](../adapters/docker/README.md#settings) in theirs.

### People

The built-in sign-in fits a few people. To take someone's access away, remove the address and apply. A token they already hold works for up to eight hours. To use an identity provider of your own, set `TANUKI_OIDC_ISSUER`, `TANUKI_OIDC_AUDIENCE` and `TANUKI_OIDC_BROWSER_CLIENT_ID` as for [`oidc`](../plugins/identity/oidc/README.md). The built-in one then doesn't run.

## Workers

Each `workers/<name>.env` runs one [worker](../crates/worker/README.md), and its name is the name of its runtime. The installer writes `claude` and `codex`. Delete a file to stop that worker. `/data` is a volume that survives upgrades, where providers with accounts keep their logins.

An OpenAI-compatible service, as `workers/openrouter.env` with `TANUKI_OPENAI_COMPATIBLE_API_KEY` in `workers/openrouter.secrets.env`:

```sh
TANUKI_WORKER_PROVIDER=openai_compatible
TANUKI_WORKER_MODELS='["example/large-model", "example/small-model"]'
TANUKI_OPENAI_COMPATIBLE_BASE_URL=https://openrouter.ai/api/v1
```

A worker reaches Core and public addresses, and no private address. Docker still looks up names for it when your DNS server has a private address, but the worker can't reach that server itself. For a model server on the same machine or network, open exactly that one:

```sh
TANUKI_WORKER_PROVIDER=openai_compatible
TANUKI_WORKER_ALLOWED_ADDRESSES=172.17.0.1:11434
TANUKI_OPENAI_COMPATIBLE_BASE_URL=http://172.17.0.1:11434/v1
TANUKI_OPENAI_COMPATIBLE_ALLOW_HTTP=true
```

`172.17.0.1` is usually the server itself as containers see it. The model server has to listen on that address, not only on `127.0.0.1`. A public address of the server counts as public, so a worker can reach what listens there.

## The way in

The proxy, Caddy, passes on `/plugins/dashboard`, `/plugins/oidc/browser` and `/sign-in`, and answers 404 to everything else. A local installation passes on everything. List what else has to be reachable in `TANUKI_PUBLIC_PATHS`, separated by spaces:

```sh
TANUKI_PUBLIC_PATHS="/events/slack /plugins/slack/oauth/callback /plugins/agent_access/mcp"
```

Before the hostname becomes public, read the [checklist](../charts/tanuki/README.md#exposing-tanuki-to-the-internet). `--acme-server` names another certificate authority than Let's Encrypt.

### Behind your own proxy

With `--behind-proxy`, Tanuki takes no public port and no certificate. It answers on `127.0.0.1:7434`, and your proxy publishes it. The same works when only a private network such as a VPN should reach Tanuki. People still need HTTPS, because browsers sign in only over HTTPS or on localhost.

For Caddy:

```
bots.example.com {
  reverse_proxy 127.0.0.1:7434
}
```

For nginx, inside the `server` block of the hostname:

```nginx
location / {
  proxy_pass http://127.0.0.1:7434;
  proxy_http_version 1.1;
  proxy_buffering off;
  proxy_read_timeout 10m;
  proxy_set_header Host $host;
  proxy_set_header X-Forwarded-For $remote_addr;
  proxy_set_header Upgrade $http_upgrade;
  proxy_set_header Connection "upgrade";
}
```

With Tailscale, `tailscale serve --bg 7434` is enough, and `--address` is the name of the machine in your tailnet.

To change the way in later, run `tanuki remove`, which keeps all data, edit `TANUKI_DOOR` (`public` or `loopback`), `TANUKI_SITE` (the hostname, or `:80` for `loopback`) and `TANUKI_LISTEN` in `~/.tanuki/tanuki/.env`, and run `tanuki apply`.

## Computers

Each bot gets a container with a volume of its own, made by the [Docker adapter](../adapters/docker/README.md). That is the only program with access to Docker, and nothing but Core can reach it. A computer reaches public addresses, and neither your server nor your network.

The browser is off. Set `TANUKI_COMPUTERS_BROWSER=true` and apply to turn it on, which downloads a larger image. `./install --browser on` does it from the start.

A container shares the server's kernel. With [gVisor](https://gvisor.dev/docs/user_guide/install/) installed in Docker, computers use it without further settings. See [Isolation](../adapters/docker/README.md#isolation) before you let people you don't trust write to your bots.

### On another machine

Computers can run elsewhere, such as on a machine at home with more memory. On that machine:

```sh
./install --computers --address computers.example.com
```

It installs only the adapter, with a certificate and a token of its own, and prints three settings. Put the address in `tanuki.env` and the other two in `secrets.env` on the server with Tanuki, and apply. While that machine is off, bots still answer and say why they can't use their computers.

#### Close the port to everyone else

The server with Tanuki needs to reach port 7437 there, and nobody else should. **`ufw` and `firewalld` don't close it.** Docker publishes a port with rules of its own, which come before theirs, so the port stays open even when they say it is denied. One of these does work:

- **A private address.** With WireGuard or another private network between the two machines, answer only there:

  ```sh
  ./install --computers --address 10.0.0.2 --listen 10.0.0.2
  ```

  On a machine that is already set up, change `TANUKI_LISTEN=7437` to `TANUKI_LISTEN=10.0.0.2:7437` in `~/.tanuki/tanuki/.env` and run `tanuki apply`. Docker can't publish on an address that doesn't exist yet, so let it start after the network. For WireGuard's `wg0`, run `sudo systemctl edit docker` and add:

  ```ini
  [Unit]
  After=wg-quick@wg0.service
  Wants=wg-quick@wg0.service
  ```
- **Your provider's firewall**, in front of the machine. Allow port 7437 from the server with Tanuki only.
- **Docker's own chain, `DOCKER-USER`**, which comes first. `eth0` is the interface to the internet and `203.0.113.10` the server with Tanuki:

  ```sh
  sudo iptables -I DOCKER-USER -i eth0 -p tcp -m conntrack --ctorigdstport 7437 ! -s 203.0.113.10 -j DROP
  ```

  This covers IPv4. IPv6 reaches the port through the machine itself, where `ufw` does close it. The rule is gone after a restart unless you save it, for example with `iptables-persistent`.

Check it from a third machine: `curl -k https://computers.example.com:7437` has to time out or be refused. Whoever reaches the port still needs the token.

## Upgrade

Run the installer again. It backs up, gets the new images and restarts what changed. It refuses a release older than the one you run. Tanuki is offline for a moment, and first finishes the turns that are running, for up to ten minutes. A computer that is awake keeps running.

With plugins of your own, [build them for the new release](../examples/folder/README.md#upgrade) first. The installer says so if you forget.

If the upgrade fails, the installer shows the last log lines and prints the command that goes back.

## Back up and restore

`tanuki backup`, and every upgrade, saves a folder in `~/.tanuki/tanuki/backups` with the database, the installation with its secrets, and a copy of your folder. Go back with:

```sh
~/.tanuki/tanuki/tanuki restore ~/.tanuki/tanuki/backups/<folder>
```

This brings back the release, the secrets and the database of that moment. What happened since is set aside in the database `tanuki_replaced` until the next restore. Your folder and the files of bots stay as they are.

A backup opens every credential that Tanuki stores, so keep it as safe as a password. Copy recent ones to another machine. The files of bots aren't in it. They are in the volumes named `tanuki-bot-<id>`.

To move to a new server, unpack `installation.tar.gz` there into `~/.tanuki/tanuki`, put your folder where `TANUKI_FOLDER` in its `.env` says, and run `tanuki restore` with the copied backup.

## Remove

```sh
~/.tanuki/tanuki/tanuki remove
```

This removes the containers and networks. The data stays, and `tanuki apply` brings everything back. With `--everything` it also deletes the database, the files of all bots and every login. Backups and your folder stay until you delete them.

## Memory and disk

Measured with Docker 29 on x64, for Core, PostgreSQL, the proxy, the sign-in, the adapter and three workers:

| State | Memory |
| --- | --- |
| At rest | 170 MiB |
| One bot with its computer awake, after eight turns | 240 MiB |
| The same bot with a page open in its browser | 360 MiB |

Commands that a bot runs come on top, up to the limit of its computer, 1.5 GiB. So does the program of Claude Code or Codex while such a worker runs a turn. Docker itself isn't counted.

Use a machine with 2 GB of free memory. The installer lets one computer be awake at once on a machine with 4 GB, and more on a larger one. When all places are taken, a bot waits for one, and an unused computer makes room.

The images take about 4.5 GB of disk, and 1 GB more with the browser. Claude Code takes another 350 MB, because its worker [downloads it](../charts/tanuki/README.md#claude-code-is-downloaded). Each bot's disk can grow to 10 GB.

## Move from k3s

Earlier installers put Tanuki in k3s on a server, or in k3d on a laptop. Such an installation keeps working, and the installer leaves it alone. You can [keep upgrading it there](../charts/tanuki/README.md#from-an-earlier-installer), or move it:

1. **Stop Core.** On a server, `kubectl` is `sudo /usr/local/bin/k3s kubectl`. On a laptop it is `~/.tanuki/bin/kubectl --kubeconfig ~/.tanuki/tanuki-local.kubeconfig`.

   ```sh
   kubectl scale deployment/tanuki --namespace tanuki --replicas 0
   ```
2. **Save the database, the secret key and your settings.**

   ```sh
   kubectl exec --namespace tanuki statefulset/tanuki-postgresql -- pg_dump --username tanuki --format custom tanuki > tanuki.dump
   kubectl get secret tanuki --namespace tanuki --output go-template='{{index .data "secret-key" | base64decode}}' > secret-key
   kubectl get deployment tanuki --namespace tanuki --output yaml > settings.yaml
   ```
3. **Save the files of bots you need.** A volume of k3s is a folder under `/var/lib/rancher/k3s/storage` whose name ends in `bot-<id>`.
4. **Free the ports.** On a server, stop k3s with `sudo /usr/local/bin/k3s-killall.sh` and `sudo systemctl disable k3s`. Going back is `sudo systemctl enable --now k3s` and scaling Core to 1.
5. **Tell the installer that you moved** by renaming `/etc/rancher/k3s/config.yaml.d/tanuki.yaml`, or on a laptop by installing with another `--name`. Then install the same version as before with `--version`.
6. **Load what you saved.**

   ```sh
   cd ~/.tanuki/tanuki
   ./tanuki stop tanuki
   sed -i "s/^TANUKI_SECRET_KEY=.*/TANUKI_SECRET_KEY=$(cat /path/to/secret-key)/" .env
   ./tanuki exec --no-TTY postgres dropdb --username tanuki --maintenance-db postgres --force tanuki
   ./tanuki exec --no-TTY postgres createdb --username tanuki --maintenance-db postgres tanuki
   ./tanuki exec --no-TTY postgres pg_restore --username tanuki --dbname tanuki --no-owner --exit-on-error < /path/to/tanuki.dump
   ./tanuki apply
   ```
7. **Carry over your settings** from `settings.yaml` to `tanuki.env` and `secrets.env`, and apply.
8. **Copy files of bots** into their new volumes once a bot has used its computer, as in `docker cp old-files/. tanuki-bot-<id>:/home/bot`. Sign in again on the profile of each bot with an account of its own.
