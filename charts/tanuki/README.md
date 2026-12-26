# Deploying Tanuki

The chart runs Core, its PostgreSQL, any number of workers and the bots' [computers](#computers). It installs on a plain k3s as well as on a managed cluster. Core and PostgreSQL run as one replica each. Every pod runs as a user without root, with a read-only root filesystem, no Linux capabilities and the default seccomp profile. Only the Core container gets a Kubernetes API token, and only while computers are enabled.

The health probes use their own `healthPort`, which no Service or policy opens, so a flood of connections can't get a healthy Core restarted.

[Install](#install) · [Upgrade](#upgrade) · [Back up and restore](#back-up-and-restore) · [Remove](#remove) · [Sign-in](#sign-in) · [Secrets](#secrets) · [Images](#images) · [Ingress](#ingress) · [Network policies](#network-policies) · [Exposing Tanuki to the internet](#exposing-tanuki-to-the-internet) · [Workers](#workers) · [Computers](#computers) · [Small machines](#small-machines) · [Moving from Docker](#moving-from-docker) · [Upgrading to bot computers](#upgrading-to-bot-computers) · [Upgrading to model providers](#upgrading-to-model-providers)

## Install

[`install`](../../install) sets up everything on a machine that has no cluster. If you have one, [use Helm](#install-with-helm).

### On a server

You need Linux with systemd on x64 or ARM64, 2 processors, 4 GB of memory, 40 GB of disk, free ports 80 and 443, and a hostname whose DNS record of type A points to the server.

```sh
curl -fsSL https://github.com/ruicaridade/tanuki/releases/latest/download/install | bash
```

It asks for the administrator's email address and the hostname, lists what it will change, and waits for your answer. To run it unattended:

```sh
./install --email ada@example.com --address bots.example.com --yes
```

What it does:

- **Installs k3s**, pinned to a version and a checksum. This is the only part that needs root. It writes `/etc/rancher/k3s/config.yaml.d/tanuki.yaml` and a drop-in for k3s's systemd unit.
- **Keeps internal ports private.** The Kubernetes API and the kubelet listen on `10.255.255.1`, an address inside the machine that the internet can't route to. Another machine on the same network segment could, and would still need credentials. PostgreSQL and Core have no port on the machine at all. Only 80 and 443 are open, and they lead to k3s's Traefik, which publishes the dashboard and the sign-in. Anyone can reach these two, and the password is all that protects them. For more, put an identity-aware proxy in front, as the [checklist](#exposing-tanuki-to-the-internet) says.
- **Gets a certificate** from Let's Encrypt and renews it. `--acme-server` names another authority. Port 80 only redirects to HTTPS.
- **Closes the server to bots.** It finds the server's public addresses, on its interfaces and in DNS, and puts them in [`nodeAddresses`](#network). Behind a provider that translates addresses, the hostname tells it the public one.
- **Creates a password** for the administrator, shows it once and keeps it only in a Kubernetes Secret.

It stops without changing anything when the machine already has a cluster or something else uses a port it needs. Your kubeconfig is never changed. Use `sudo /usr/local/bin/k3s kubectl` to look at the cluster.

A bot's computer on such a server is a hardened container that shares the server's kernel. That is weaker than gVisor and much weaker than a virtual machine: see [Isolation](#isolation) before you let people you don't trust write to your bots.

### On a laptop

With Docker on Linux or macOS, `./install --local` does the same in a k3d cluster named `tanuki-local`. It answers on `http://localhost:7434`, only to your own machine. Choose other ports with `--port` and `--sign-in-port`, and another name with `--name`.

### Settings

`./install --help` lists every option. Pass more [values](values.yaml) for the chart with `--values <file>`. They are kept, so give them once. Lists such as `plugins`, `workers` and `env` are replaced as a whole. To see what is set now, run `sudo ~/.tanuki/bin/helm get values tanuki --namespace tanuki --kubeconfig /etc/rancher/k3s/k3s.yaml`.

To receive events from a service, list its plugin in `ingress.eventPlugins` and `plugins`.

With a mirror, name it with `--registry registry.example/tanuki`. It has to hold `charts/tanuki`, `tanuki`, `tanuki-worker`, `tanuki-kubernetes` and `tanuki-computer`, or `tanuki-computer-slim` when you turn the [browser](#browser) off. `--chart` takes the chart from elsewhere, such as a folder, and `--version` picks the release. `--registries` gives a new cluster a [`registries.yaml`](https://docs.k3s.io/installation/private-registry) with your mirrors and logins.

`./install --context <name>` installs into a cluster from your kubeconfig, after you confirm. It leaves publishing the address to [you](#ingress).

### Check the script first

Each release holds `install`, its checksum in `SHA256SUMS`, and an attestation:

```sh
curl -fsSLO https://github.com/ruicaridade/tanuki/releases/latest/download/install
curl -fsSL https://github.com/ruicaridade/tanuki/releases/latest/download/SHA256SUMS | grep ' install$' | sha256sum --check
gh attestation verify install --repo ruicaridade/tanuki
bash install
```

### Install with Helm

Each [release](https://github.com/ruicaridade/tanuki/releases) publishes this chart and the images it runs, all under the release's version. These values give you a dashboard, a sign-in and two model providers:

```yaml
publicUrl: https://bots.example.com
adminEmails: [ada@example.com]

plugins:
  - activity
  - agent_access
  - chat
  - computers
  - dashboard
  - maintenance
  - memory
  - oidc
  - outcomes
  - schedules
  - skill_packages
  - workflows

signIn:
  enabled: true
  callbackPaths: [/plugins/dashboard/]

env:
  - name: TANUKI_OIDC_ISSUER
    value: $(TANUKI_SIGN_IN_ISSUER)
  - name: TANUKI_OIDC_AUDIENCE
    value: tanuki
  - name: TANUKI_OIDC_BROWSER_CLIENT_ID
    value: tanuki

workers:
  - name: claude
    provider: claude_code
    runtimeName: claude
    turns: 4
    storage:
      size: 1Gi
    env:
      - name: TANUKI_CLAUDE_CODE_HOME
        value: /data
  - name: codex
    provider: codex
    turns: 4
    storage:
      size: 1Gi
    env:
      - name: TANUKI_CODEX_HOME
        value: /data

ingress:
  enabled: true
  className: nginx
  annotations:
    cert-manager.io/cluster-issuer: letsencrypt
  tls:
    - hosts: [bots.example.com]
      secretName: tanuki-tls
  publicPaths:
    - path: /plugins/dashboard
      pathType: Prefix
    - path: /plugins/oidc/browser
      pathType: Exact
```

Change `ingress` to suit your controller. If your nodes have public addresses, list them in [`nodeAddresses`](#network). Then install with Helm 3.8 or later:

```sh
helm upgrade --install tanuki oci://ghcr.io/ruicaridade/charts/tanuki --version <version> \
  --namespace tanuki --create-namespace --values values.yaml
```

Helm prints how to read the password. The chart in a checkout has no images of its own version, so set `image.tag` to a release or [build your own](#build-your-own-images) when you install from `charts/tanuki`.

## Upgrade

Run the installer again. It gets the new images while Tanuki still runs, backs up the database, and then upgrades. When nothing would change, it does nothing. It refuses a release older than the one you run. It keeps your values, Secrets and disks, and leaves k3s at the version it installed. [Upgrade k3s](https://docs.k3s.io/upgrades/manual) yourself, one minor version at a time.

Tanuki is offline while it restarts, and first finishes the turns that are running, for up to ten minutes.

If the upgrade fails, the installer says so, shows the last log lines and prints the command that goes back to the backup. Until you run it, nothing of your data is lost.

With Helm, back up the database and run `helm upgrade` with a newer version. Going back takes the database from before the upgrade as well, because an older release can't use a newer database.

## Back up and restore

An upgrade with the installer saves a folder under `~/.tanuki/backups` that holds the database, your values and the release it belongs to. Go back to it with:

```sh
./install --restore ~/.tanuki/backups/<folder>
```

This stops Tanuki, restores the database next to the current one, swaps the two and rolls the release back. What happened since the backup is set aside in the database `tanuki_replaced` until the next restore. Files on the bots' computers stay as they are.

The installer never deletes backups. Remove old ones yourself, and copy recent ones to another machine.

A backup doesn't hold the Secrets. Stored credentials in the database can only be opened with the secret key, so keep a copy of it apart from the backups, as in a password manager:

```sh
sudo /usr/local/bin/k3s kubectl get secret tanuki --namespace tanuki --output go-template='{{index .data "secret-key" | base64decode}}'
```

To move to a new server, create the namespace `tanuki` and in it a Secret with that key, [name it](#secrets) in `existingSecret`, install the version in the backup's `release` file, stop Core and load `database.dump` with `pg_restore`, as in [Moving from Docker](#moving-from-docker).

## Remove

This deletes Tanuki with its database and the files of all bots. On a server:

```sh
sudo /usr/local/bin/k3s-uninstall.sh
sudo rm --recursive --force /etc/systemd/system/k3s.service.d
sudo ip address delete 10.255.255.1/32 dev lo
```

On a laptop:

```sh
~/.tanuki/bin/k3d cluster delete tanuki-local
```

Then delete `~/.tanuki`, which also holds the backups.

## Sign-in

`signIn.enabled` runs a small OpenID Connect provider, [Dex](https://dexidp.io), in Core's pod. It creates a password for each address in `signIn.emails`, or in `adminEmails` when that is empty, and publishes `/sign-in` through the Ingress. Read the passwords with:

```sh
kubectl get secret tanuki-sign-in --namespace tanuki --output go-template='{{.data.passwords | base64decode}}'
```

- **Add someone** by adding their address and upgrading. Everyone keeps their password. Remove the address to take their access away. A token they already hold works for up to eight hours.
- **Replace all passwords** by deleting the Secret, upgrading and restarting Core with `kubectl rollout restart deployment/tanuki --namespace tanuki`.
- **Addresses.** `publicUrl` has to start with `https://`. Only `http://localhost` may do without, and then the provider listens on `signIn.port` of the same machine.
- **For Core,** the chart sets `TANUKI_SIGN_IN_ISSUER`, which you pass on in `env`. The client and the audience are both `tanuki`. `signIn.callbackPaths` lists the pages that people return to.

It fits a few people. For a company, leave it off and connect your own identity provider.

## Secrets

The chart generates these Secrets on the first install and reads them back from the cluster on every upgrade: `TANUKI_SECRET_KEY`, the PostgreSQL password, the token of each worker without a `secretName`, and the passwords of the built-in sign-in. `helm uninstall` keeps them. A renderer without cluster access, such as `helm template` in a GitOps pipeline, can't read them back and would generate new ones each time. Core could then no longer open its stored credentials or its database. Create the Secrets yourself and name them:

| Value | Keys the Secret needs |
| --- | --- |
| `existingSecret` | `secret-key`, a long random value |
| `postgresql.existingSecret` | `password`, and `database-url` as `postgresql://<user>:<password>@<service>:5432/<database>`, where `<service>` is the PostgreSQL Service |
| `workers[].secretName` | `token`, and register the token in [`TANUKI_RUNTIMES`](#workers) |
| `signIn.existingSecret` | `config.yaml`, a Dex configuration whose issuer is `<publicUrl>/sign-in` and whose port is `signIn.port` |

A Secret that the chart generated earlier has the right keys and survives the switch, so you can name that one.

With `postgresql.enabled: false`, set `TANUKI_DATABASE_URL` through `env` and add `?sslmode=verify-full` when the server offers TLS. The bundled PostgreSQL doesn't, so keep it on a trusted cluster network.

## Images

The published chart runs the published images of its own version, for Linux on x64 and ARM64:

| Image | Holds | Size on x64 |
| --- | --- | --- |
| `ghcr.io/ruicaridade/tanuki` | Core and the worker | 250 MB |
| `ghcr.io/ruicaridade/tanuki-worker` | The worker and the `codex` program | 440 MB |
| `ghcr.io/ruicaridade/tanuki-kubernetes` | The [adapter](#computers) that runs computers | 95 MB |
| `ghcr.io/ruicaridade/tanuki-computer` | What a [computer](#computers) runs, with Chromium and Playwright | 2.0 GB |
| `ghcr.io/ruicaridade/tanuki-computer-slim` | The same without a browser | 1.4 GB |

Check that the release workflow built what you run:

```sh
gh attestation verify oci://ghcr.io/ruicaridade/tanuki:<version> --repo ruicaridade/tanuki
gh attestation verify oci://ghcr.io/ruicaridade/tanuki-worker:<version> --repo ruicaridade/tanuki
gh attestation verify oci://ghcr.io/ruicaridade/tanuki-kubernetes:<version> --repo ruicaridade/tanuki
gh attestation verify oci://ghcr.io/ruicaridade/tanuki-computer:<version> --repo ruicaridade/tanuki
gh attestation verify oci://ghcr.io/ruicaridade/tanuki-computer-slim:<version> --repo ruicaridade/tanuki
gh attestation verify oci://ghcr.io/ruicaridade/charts/tanuki:<version> --repo ruicaridade/tanuki
```

Set `image.digest`, `workerImage.digest`, `computers.image.digest`, `computers.adapter.image.digest` and `postgresql.image.digest` to a `sha256:` digest to run exactly the image you checked. A tag can be moved. A worker's `image` is a full reference and takes a digest directly, as in `registry.example/tanuki-runtime@sha256:...`.

### Claude Code is downloaded

No published image holds the `claude` program, because its licence doesn't allow passing it on. A worker with `provider: claude_code` downloads the version that this release was tested with from npm when it first starts. It checks the download against a hash in its own code and keeps the program on its `storage`, so later starts download nothing. A release with a newer version replaces it. Other workers download nothing.

- **Network.** The worker needs HTTPS to `registry.npmjs.org`. The chart's [network policy](#network-policies) allows it. Behind a proxy, set `HTTPS_PROXY` in the worker's `env`.
- **Disk.** The program takes 350 MB and another 170 MB while it is installed. The default `storage.size` of 1 GiB has room for both.
- **When npm can't be reached,** the worker logs the reason and keeps trying. It takes no turns until the program is there.
- **Without access to npm,** put the program in an image of your own and name it in [`TANUKI_CLAUDE_CODE_PROGRAM`](../../plugins/models/claude_code/README.md).

### Build your own images

Build them from [`images/Dockerfile`](../../images/Dockerfile) and push them to your registry:

```sh
docker build --file images/Dockerfile --target tanuki --tag registry.example/tanuki:1 .
docker build --file images/Dockerfile --target computer --tag registry.example/tanuki-computer:1 .
docker build --file images/Dockerfile --target computer-slim --tag registry.example/tanuki-computer-slim:1 .
docker build --file images/Dockerfile --target worker --tag registry.example/tanuki-worker:1 .
docker build --file images/Dockerfile --target kubernetes --tag registry.example/tanuki-kubernetes:1 .
```

Name them in `image`, `computers.image`, `computers.adapter.image` and `workerImage`, or name an image for one worker in its own `image`. All of them follow `image.tag` when their own tag is empty:

```yaml
image:
  repository: registry.example/tanuki
  tag: "1"
workerImage:
  repository: registry.example/tanuki-worker
computers:
  image:
    repository: registry.example/tanuki-computer
  adapter:
    image:
      repository: registry.example/tanuki-kubernetes
```

## Ingress

`ingress.enabled` publishes the paths in `ingress.publicPaths` and `/events/<plugin>` for each name in `ingress.eventPlugins`. Both are empty by default, and each plugin's README names the addresses it needs. The Ingress needs a hostname and takes it from `ingress.host`, or from `publicUrl` when that is empty.

End TLS at this Ingress with `ingress.tls`, or at an edge in front of it. The chart renders without `ingress.tls` because it can't see your edge. Credentials and sign-in codes pass through here, so don't leave both out. If an edge does it, make sure nobody can reach Core around that edge.

## Network policies

`networkPolicy.enabled` is off by default because the chart can't guess who should reach Core. Turn it on and name those peers, usually your ingress controller:

```yaml
networkPolicy:
  enabled: true
  from:
    - namespaceSelector:
        matchLabels:
          kubernetes.io/metadata.name: ingress-nginx
```

Your cluster's network plugin has to enforce network policies. The chart then allows:

| Pods | Incoming | Outgoing |
| --- | --- | --- |
| Core | `networkPolicy.from` and the workers | Everything |
| PostgreSQL | Core | Everything |
| Workers | Nothing | DNS in `kube-system`, Core and public addresses |
| The computers' adapter | Core | Everything |

Private ranges and the cloud's metadata address are closed to workers with their own Deployment. Computers have [policies of their own](#network), which are always on. Core's outgoing traffic stays open because its plugins and MCP servers may be anywhere. Restrict it with your own policy if you know the destinations.

`networkPolicy.workerEgress` adds egress rules for whatever else a worker needs:

```yaml
networkPolicy:
  workerEgress:
    - to:
        - ipBlock:
            cidr: 169.254.170.23/32
      ports:
        - protocol: TCP
          port: 80
    - to:
        - ipBlock:
            cidr: 10.0.12.0/24
      ports:
        - protocol: TCP
          port: 443
```

The first rule is the EKS Pod Identity agent. The second stands for a private endpoint. You need a rule for each of these that you use:

- **Pod identity.** EKS Pod Identity needs the agent's address above. IAM roles for service accounts need only the public AWS STS endpoint, which is open. GKE's Workload Identity answers on the metadata address, so open only that address and the ports GKE lists.
- **Private endpoints.** Add the subnets of VPC endpoints for models, storage or STS, on port 443.
- **Core through a private load balancer.** Workers use their `url`, which often resolves to an internal load balancer or to the ingress controller's pods. Add that peer.
- **A node-local DNS cache.** Add `169.254.20.10/32` on port 53, over UDP and TCP.
- **Telemetry collectors** and other services in the cluster.

An empty `to` in a rule opens every address.

The rules for public addresses also open your own. List the public addresses of your nodes, IPv4 and IPv6, in `nodeAddresses`, and the public ranges of your pods in `networkPolicy.workerEgressExcept`. Otherwise a worker can reach the Kubernetes API, the kubelet and SSH there, and your provider's firewall never sees traffic that stays on the machine:

```yaml
networkPolicy:
  workerEgressExcept:
    - 198.51.100.0/24
    - 2001:db8:5678::/64
```

If workers use Core's public hostname and it points to such an address, add a rule for that address and port to `networkPolicy.workerEgress`. Workers that run beside Core, without a `url`, share its pod and its open outgoing traffic, so neither value applies to them.

## Exposing Tanuki to the internet

Work through this list before a hostname becomes public. The examples use Cloudflare. Any edge with a firewall and an identity-aware proxy does the same job.

1. **Publish only what other services call.** That is `/events/<plugin>` for Slack, Sentry, Telegram, iMessage and Google Drive, the sign-in callbacks `/plugins/slack/oauth/callback` and `/plugins/github/apps/callback`, and Linear's bot pictures under `/plugins/linear/avatars/`. Leave out those you don't use. Each event path checks the sender's signature or token, and each callback checks a sealed, short-lived state.
2. **Put the dashboard and the API behind an identity-aware proxy**, such as Cloudflare Access. Tanuki still decides who may do what.
3. **Check the proxy's token in Core.** Enable [`cloudflare_access`](../../plugins/identity/cloudflare_access/README.md), which verifies the signed assertion on each request that needs a person and signs that person in. It refuses requests that also carry an `Authorization` header, so it replaces `oidc` on that hostname. If you keep [`oidc`](../../plugins/identity/oidc/README.md) behind another proxy, Core checks its own token but not the proxy's.
4. **Close the way around the edge.** Core should accept connections from the edge only. Use a tunnel, or limit the load balancer to the edge's addresses and turn on `networkPolicy`. Otherwise anyone who finds the address skips every rule you set.
5. **Give workers their own route.** They send their pool's token and can't pass a browser sign-in. Use a private address, or a rule that admits `/plugins/<runtime>/` only from their networks.
6. **Set `clientAddressHeader`** to the header in which the edge writes the caller's address, `cf-connecting-ip` at Cloudflare. Set it only when the edge overwrites that header and step 4 is done, because a direct caller can write any address in it.
7. **Turn on the firewall's managed rules in blocking mode, and rate limits.** Count requests per token where the edge can, and per address elsewhere. Webhooks from one service share a few addresses, so give event paths a higher limit. Exempt the worker routes from content rules, since turns carry code and shell commands.
8. **Keep the API documentation off.** `apiDocs` is `false` by default. When it's on, `/docs` and `/openapi.json` list every route.
9. **Protect staging and preview hosts the same way.** They often hold real credentials.

### Notice abuse

- Core logs a line for every request under `tanuki::access`, with its method, path and status. Alert on bursts of 401 and 403. Compare them with the edge's own log to find requests that came around it.
- The Activity page shows changes to a bot's profile, sharing, skills, connections and subscriptions, along with its turns.
- `user.created`, `connection.created`, `connection.updated` and `tanuki.hook.failed` are events too. An admin can build a workflow that posts them to a channel.

### Revoke access

- **A person.** End their sessions at the identity provider and disable the account. A token they already hold works until it expires, so keep token lifetimes short. Remove their access to bots.
- **A worker pool.** Delete the Secret `<release>-workers`, upgrade with the same values and restart Core and the workers. This replaces all tokens that the chart created. For a token of your own, replace it in `TANUKI_RUNTIMES` and in the worker's Secret, then restart both.
- **A direct MCP client.** Remove or replace its entry in `TANUKI_MCP_GRANTS` and restart Core.
- **Stored credentials.** If the database or `TANUKI_SECRET_KEY` may have leaked, first replace the credentials at each connected service. Then change the key, restart Core and enter the new credentials. Core can't read anything sealed with the old key.

## Workers

List the workers under `workers`. The chart creates a token for each and registers them in Core as [worker pools](../../plugins/harnesses/remote/README.md), under the worker's `runtimeName` or else its `provider`.

To manage the tokens yourself, give every worker a `secretName`, an existing Secret with a `token` key. Then register the pools through `TANUKI_RUNTIMES`, taken from a Secret as well because it holds the tokens:

```yaml
env:
  - name: TANUKI_RUNTIMES
    valueFrom:
      secretKeyRef:
        name: tanuki-runtimes
        key: runtimes
```

- **Without `url`** a worker runs as a container next to Core and reaches it over loopback. This is the least to run and to secure. It restarts together with Core.
- **With `url`** it gets a Deployment of its own, with `replicas`, a service account, nodes and a network policy. `url` is Core's HTTPS address, on a path that supports long polling. Allow the worker to reach it through your ingress and [network policy](#network-policies).

Workers receive no database configuration. The commands of a bot run on its computer, never on a worker.

```yaml
workers:
  - name: assistants
    image: registry.example/tanuki-runtime:1
    provider: bedrock
    runtimeName: research
    replicas: 2
    url: https://core.example
    models: ["my-model-id"]
```

`provider` names the [model provider](../../crates/worker/README.md#model-providers). `models` can be left out when the provider lists its own, and takes [descriptions](../../crates/worker/README.md#models) as well as IDs.

The worker's `name` labels the Kubernetes deployment. Set `runtimeName` to match the runtime's name in Core. For example, this worker accepts turns for `research:my-model-id`. When omitted, the worker uses the name of its provider.

### A hosted service

[OpenAI-compatible services](../../plugins/models/openai_compatible/README.md), such as OpenRouter, take an address and a key from an existing Secret:

```yaml
workers:
  - name: openrouter
    provider: openai_compatible
    runtimeName: openrouter
    secretName: openrouter-worker
    models: ["example/large-model", "example/small-model"]
    env:
      - name: TANUKI_OPENAI_COMPATIBLE_BASE_URL
        value: https://openrouter.ai/api/v1
      - name: TANUKI_OPENAI_COMPATIBLE_API_KEY
        valueFrom:
          secretKeyRef:
            name: openrouter
            key: api-key
```

### A model server in the cluster

A server such as Ollama usually speaks plain HTTP. Allow that explicitly, and only on a network you trust:

```yaml
workers:
  - name: ollama
    provider: openai_compatible
    runtimeName: ollama
    secretName: ollama-worker
    env:
      - name: TANUKI_OPENAI_COMPATIBLE_BASE_URL
        value: http://ollama.models.svc.cluster.local:11434/v1
      - name: TANUKI_OPENAI_COMPATIBLE_ALLOW_HTTP
        value: "true"
      - name: TANUKI_OPENAI_COMPATIBLE_CONTEXT_WINDOW
        value: "32768"
```

A worker with a `url` has a network policy that closes private addresses, so also open the server to it:

```yaml
networkPolicy:
  workerEgress:
    - to:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: models
      ports:
        - port: 11434
```

### Workers with a disk

A provider that [keeps a login for each bot](../../crates/worker/README.md#providers-with-accounts) needs a disk. `storage` creates a volume, mounts it at `mountPath` and limits the worker to one replica. `helm uninstall` keeps the volume:

```yaml
workers:
  - name: claude
    provider: claude_code
    turns: 4
    storage:
      size: 1Gi
      mountPath: /data
    env:
      - name: TANUKI_CLAUDE_CODE_HOME
        value: /data
```

`storage.storageClassName` picks a class and `storage.existingClaim` a volume of your own. Anyone who can read the volume can use the accounts on it.

### Running workers

Set `command` for an image whose worker isn't called `tanuki-worker`. For a worker with a `url`, `nodeSelector`, `tolerations` and `affinity` choose its nodes. The values of the same name at the top level apply to Core only.

Administrative controls are on the bot profile for the selected runtime. Each worker runs one turn at a time. Raise `turns`, or add workers or replicas, to run more. Each of those turns shows up as a worker of its own. Drain stops new claims and leaves the current turn running. Wait for it to finish before upgrading. SIGTERM also stops polling after the current request. Set `gracePeriod` above the longest turn plus the claim timeout.

Requests and limits have defaults. Core with twelve plugins used 13 MiB idle and 47 MiB under four growing conversations and constant dashboard requests. A worker used 4 MiB idle and 39 MiB during turns. PostgreSQL used about 200 MiB. The 1 GiB limits leave room for files, which are held in memory on their way. There is no CPU limit, so a burst isn't throttled. Set `workers[].resources` to replace `workerResources` for one worker.

On SIGTERM Core waits for claimed turns before it stops. Keep `lifecycle.terminationGracePeriodSeconds` at 600 or more. Workers must be able to reach the terminating pod during that time, so check that your ingress keeps routing to it. If they can't, turns [resume](../../plugins/harnesses/remote/README.md#recovery) on the new pod.

Worker registrations and controls are local to the running core process. Revoking a registration invalidates its live lease. To remove access permanently rotate that pool's secret and restart core after draining.

## Computers

`computers.enabled` gives every bot [a computer of its own](../../plugins/infrastructure/computers/README.md), a pod with a persistent disk. It is on by default. Add `computers` to `TANUKI_PLUGINS` as well. The chart creates:

- A namespace that holds nothing else, `<release>-computers` unless `computers.namespace` names one. It enforces the `restricted` Pod Security level. `helm uninstall` keeps it, because deleting it would delete the bots' files.
- The [adapter](../../adapters/kubernetes/README.md) that runs the pods, as a Deployment named `<release>-computers`. Core reaches computers only through it.
- A service account for the adapter. In that namespace it creates, reads and deletes its own pods and disks, and creates and deletes its own Secrets. It can't read a Secret or run commands in a pod. A ClusterRole lets it list RuntimeClasses. No other pod of the chart has access to the Kubernetes API.
- A Secret with the token and the certificate between Core and the adapter, kept across upgrades.
- Network policies that close everything except DNS and public addresses to computers, let only the adapter connect to them, and let only Core connect to the adapter.

Set `computers.createNamespace: false` to create the namespace yourself.

To run computers somewhere else, such as on another server, set `computers.adapter.url` to the address of [an adapter there](../../adapters/README.md#core-and-computers-on-different-machines) and `computers.adapter.existingSecret` to a Secret with its `token`, and `certificate` if no public authority signed its certificate. The chart then creates none of the above.

### Browser

Bots can use a browser on their computers. To leave it out:

```yaml
computers:
  browser:
    enabled: false
```

The browser's tools, their permissions and the live view then disappear, and computers run a smaller image, whose name is `computers.image.repository` with `-slim` at the end. If you set `computers.image.digest`, take the digest of that image.

Chromium closes after `computers.browser.idleSeconds`, two minutes by default, when nobody uses or watches it. The [plugin's README](../../plugins/infrastructure/computers/README.md#browser) says what the bot notices.

### Isolation

Without further setup a computer is a hardened container, which shares the kernel of its node. Someone who breaks out of it reaches the node. The Computers page warns about this. Install a stronger runtime and Tanuki uses it at the next start of each computer:

| Runtime | How to get it |
| --- | --- |
| AWS Nitro | EKS Auto Mode with Kubernetes 1.36 or later has the RuntimeClass `isolated-sandbox`. Outside Auto Mode it needs a custom AMI |
| Kata Containers | Install it on nodes with hardware virtualization. It brings its own RuntimeClasses |
| gVisor | Install `runsc` on the nodes and create a RuntimeClass named `gvisor` |

`computers.isolation` sets the order and what is allowed. A bot whose profile asks for more than the cluster has is refused, and the person who wrote to it is told why.

### Network

Your cluster's network plugin has to enforce network policies. Each computer checks this before it runs anything, so on a cluster that ignores policies no computer starts and the reason names the address that was open.

- **k3s** enforces them by default.
- **EKS** doesn't until you turn it on. In Auto Mode, create the ConfigMap `amazon-vpc-cni` in `kube-system` with `enable-network-policy-controller: "true"`. With the managed add-on, set `enableNetworkPolicy` in its configuration.
- **DNS outside the cluster's pods.** The policies allow DNS to pods in `kube-system`. EKS Auto Mode answers on each node instead, so set `computers.dnsAddresses` to the address of the cluster's DNS service, such as `172.20.0.10/32`. Do the same for a node-local cache.
- **Your nodes' own public addresses, IPv4 and IPv6, go in `nodeAddresses`.** Public ranges of your pods go in `computers.egressExcept`. The policies open all public addresses, and traffic from a computer to its own node never leaves the machine, so your provider's firewall doesn't stop it. A bot could reach the Kubernetes API on 6443, the kubelet on 10250, SSH and your ingress controller.

  ```yaml
  nodeAddresses:
    - 203.0.113.7
    - 2001:db8:1234::1
    - 2001:db8:1234::/64
  ```

  A provider that gives a machine one IPv6 address usually routes the whole `/64` to it, so exclude all of it.
- **The check covers these addresses and those that Kubernetes knows for the node**, on ports 22, 443, 6443 and 10250. A range in `nodeAddresses` is closed but not checked. Add other places to the check with `computers.blockedAddresses`, as in `192.0.2.4:5432`.
- **Right after a pod starts,** the network plugin may need a few seconds to apply the policies. The computer runs nothing until its check finds every address closed.

`computers.allowOpenNetwork` starts computers even when the check fails. A bot could then reach your private network.

### Disk and memory

Each computer gets a disk of `computers.disk.gigabytes` from `storageClassName`. Choose a class whose volumes can move between nodes, or keep all computers on one node with `nodeSelector`. With zones, use a class with `WaitForFirstConsumer`.

k3s's `local-path` puts the files on the node's own disk and doesn't enforce the size. The computer then [measures itself](../../plugins/infrastructure/computers/README.md#the-disk), which stops accidents but not a determined program, so leave free space on the node or use another class.

`computers.awakeLimit` says how many can be awake at once. When all are busy, the next turn waits and the person is told. Multiply it by `computers.resources.limits.memory` to see what they can use at most.

## Small machines

Measured on a single k3s node with its defaults:

| State | Memory |
| --- | --- |
| At rest: k3s, PostgreSQL, Core and three workers | 1.4 GiB |
| With one computer that runs Chromium | 2.0 GiB |

Use a machine with 2 processors, 4 GB of memory and 40 GB of disk. The chart's defaults fit it: two computers awake at once, with 1536 MiB each at most. Set `computers.awakeLimit: 1` when bots often use the browser at the same time.

[The installer](#on-a-server) sets this up, with as many computers awake as the memory allows. To do it by hand, k3s has everything the chart needs: Traefik for the Ingress, `local-path` for disks and network policies. Install it with secrets encrypted at rest:

```sh
curl -sfL https://get.k3s.io | sh -s - --secrets-encryption
```

By default k3s opens the Kubernetes API on 6443 and the kubelet on 10250 on every address. Close both in your firewall, and set [`nodeAddresses`](#network) before any bot uses its computer.

Without access to a registry, put the images in `/var/lib/rancher/k3s/agent/images` as archives from `docker save`, and set `image.pullPolicy: Never`. k3s loads them when it starts and never cleans them up. An image that you import by hand instead can disappear when the disk fills up, because no pod uses the computer's image while all computers sleep.

## Moving from Docker

Tanuki runs bots' commands only in Kubernetes. To move an installation that runs in Docker to k3s on the same machine or another:

1. **Prepare.** Read [Upgrading to bot computers](#upgrading-to-bot-computers). Install k3s. If the old proxy uses ports 80 and 443, k3s can't take them until it stops.
2. **Stop** Core and the workers, and leave PostgreSQL running. Bots are offline from here.
3. **Save the database** with the tools of its own version: `docker exec <postgres> pg_dump --username <user> --format custom <database> > tanuki.dump`. Keep a copy elsewhere.
4. **Keep the secret key.** Every stored credential is sealed with it. Create the namespace and a Secret with the old value, and set `existingSecret: tanuki-key`:

   ```sh
   kubectl create namespace tanuki
   kubectl create secret generic tanuki-key --namespace tanuki --from-file=secret-key=secret-key.txt
   ```

   The file must hold the key without a newline at the end.
5. **Write the values.** Carry over each environment variable through `env`, taking secrets from Secrets. Add `computers` to `TANUKI_PLUGINS`, and list the old workers under `workers` without a `url`. If the machine has public addresses, put them in `computers.egressExcept`, such as `203.0.113.7/32` and `2001:db8:1234::/64`. Without them a computer could reach the machine's own Kubernetes API and SSH, so it refuses to start.
6. **Restore before Core starts.** Install the chart with `replicaCount: 0`, so only PostgreSQL runs. Then load the dump and scale Core up:

   ```sh
   helm install tanuki oci://ghcr.io/ruicaridade/charts/tanuki --version <version> \
     --namespace tanuki --values values.yaml --set replicaCount=0
   kubectl exec --stdin --namespace tanuki tanuki-postgresql-0 -- \
     pg_restore --username tanuki --dbname tanuki --no-owner --exit-on-error < tanuki.dump
   helm upgrade tanuki oci://ghcr.io/ruicaridade/charts/tanuki --version <version> \
     --namespace tanuki --values values.yaml
   ```

   The new PostgreSQL must be the same version or newer. Core migrates the database when it starts.
7. **Move bot files if you need them.** Old workspaces hold one folder per conversation. Wake the bot by asking for a command, then copy what matters into its home folder. The pod is named `bot-` and the bot's ID without hyphens:

   ```sh
   tar --create --directory old-workspace . \
     | kubectl exec --stdin --namespace tanuki-computers bot-<id> -- tar --extract --directory /home/bot
   ```
8. **Sign in again** on the profile of each bot that uses an account of its own. Don't copy old logins, because they belong to one machine.
9. **Point the domain** at k3s, write to a bot and have it run a command. Keep the old installation stopped but in place until you are satisfied. Going back means starting it again with its own database, without anything that happened since.

## Upgrading to bot computers

This release replaces workspaces on the worker, and everything that ran on Amazon Bedrock AgentCore. Bedrock as a [model provider](../../plugins/models/bedrock/README.md) stays. Back up the database first: the migration can't be undone.

1. Let running turns finish, then stop Core and all workers. They must be upgraded together, because the worker protocol has a new version.
2. Remove the settings that are gone: `TANUKI_WORKER_WORKSPACE_DIR`, `TANUKI_WORKER_READABLE_PATHS`, `TANUKI_WORKER_WRITABLE_PATHS`, `TANUKI_RUNTIME_TRANSFER_BYTES`, `workers[].claimName` and everything about AgentCore and the `browser` plugin. In `TANUKI_RUNTIMES`, `minimum` now takes `computer`, one of `any`, `sandbox` and `vm`, in place of `harness` and `workspace`.
3. Add `computers` to `TANUKI_PLUGINS`. If you build your own images, build the `computer` image too and set `computers.image`. Without that plugin bots still answer, but have no shell or files.
4. Upgrade, then open the Computers page. It names each bot that can't run on this cluster.
5. Follow [Upgrading to model providers](#upgrading-to-model-providers).

What changes for bots:

- **A bot that asked for isolation now asks for a virtual machine.** On a cluster without Nitro or Kata, such as plain k3s, its turns are refused until you install such a runtime or lower the isolation in its profile.
- **A bot on an AgentCore runtime** needs another model.
- **A bot that used the browser tool** needs a file or shell tool, and its owner allows the [`browser_*` tools](../../plugins/infrastructure/computers/README.md#browser) under **Permissions**.
- **All conversations of a bot share one disk.** Files of old workspaces aren't moved.
- **Code steps in workflows** run in a pod without network. A step that was saved with another policy has to be opened and saved again by an admin.

The migration drops the tables `browser_sessions` and `tanuki_migrations_browser`, removes the browser tool from every bot and rewrites each bot's isolation setting.

## Upgrading to model providers

Every model now comes from a model provider in the worker, and Claude Code and Codex are two of them. They no longer run on a bot's computer. Upgrade Core, the workers and the computer image together, because the worker protocol has a new version.

1. In `TANUKI_RUNTIMES`, give every entry a `name` and remove `harness`. Models can be left out.
2. On each worker, set `provider` in place of `harness`: `claude_code` for `claude` and `codex` for `codex`. Set `runtimeName: claude` to keep the model IDs of bots on Claude Code. Give both kinds `storage`, a home folder and the `tanuki-worker` image, which is the default, as in [Workers](#workers).
3. Move these values to `env`, since the chart no longer knows them:

   | Old value | Variable |
   | --- | --- |
   | `oidc.issuer` | `TANUKI_OIDC_ISSUER` |
   | `oidc.audience` | `TANUKI_OIDC_AUDIENCE` |
   | `oidc.browserClientId` | `TANUKI_OIDC_BROWSER_CLIENT_ID` |
   | `archiveBucket` | `TANUKI_ARCHIVE_BUCKET` |

4. List the public paths of your plugins in `ingress.publicPaths`. The chart used to publish `/events/slack`, `/plugins/slack/oauth/callback` and `/plugins/linear/avatars/` by itself:

   ```yaml
   ingress:
     publicPaths:
       - path: /events/slack
         pathType: Exact
   ```
5. Check the model of each bot on Claude Code or Codex. A short name such as `sonnet` works only while the worker's `models` lists it.
6. Ask the owners of those bots to sign in on the bot's profile. The old logins are deleted from the database, and a login that Codex wrote to a computer stays there until you delete it or reset the computer.

Conversations of bots on Claude Code and Codex start over, because the programs kept them on the computers. What the bots remember stays.
