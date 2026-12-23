# Deploying Tanuki

The chart runs Core, its PostgreSQL and any number of workers. Core and PostgreSQL run as one replica each. Every pod runs as a user without root, with a read-only root filesystem, no Linux capabilities, the default seccomp profile and no Kubernetes API token.

The health probes use their own `healthPort`, which no Service or policy opens, so a flood of connections can't get a healthy Core restarted.

[Secrets](#secrets) · [Images](#images) · [Ingress](#ingress) · [Network policies](#network-policies) · [Exposing Tanuki to the internet](#exposing-tanuki-to-the-internet) · [Workers](#workers)

## Secrets

The chart generates `TANUKI_SECRET_KEY` and the PostgreSQL password on the first install, and reads them back from the cluster on every upgrade. A renderer without cluster access, such as `helm template` in a GitOps pipeline, can't read them back and would generate new ones each time. Core could then no longer open its stored credentials or its database. Create the Secrets yourself and name them:

| Value | Keys the Secret needs |
| --- | --- |
| `existingSecret` | `secret-key`, a long random value |
| `postgresql.existingSecret` | `password`, and `database-url` as `postgresql://<user>:<password>@<service>:5432/<database>`, where `<service>` is the PostgreSQL Service |

A Secret that the chart generated earlier has the right keys and survives the switch, so you can name that one.

With `postgresql.enabled: false`, set `TANUKI_DATABASE_URL` through `env` and add `?sslmode=verify-full` when the server offers TLS. The bundled PostgreSQL doesn't, so keep it on a trusted cluster network.

## Images

Set `image.digest` and `postgresql.image.digest` to a `sha256:` digest to run exactly the image you checked. A tag can be moved. A worker's `image` is a full reference and takes a digest directly, as in `registry.example/tanuki-runtime@sha256:...`.

## Ingress

`ingress.enabled` publishes the paths in `ingress.publicPaths` and `/events/<plugin>` for each name in `ingress.eventPlugins`. It needs a hostname and takes it from `ingress.host`, or from `publicUrl` when that is empty.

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

A worker may run commands that a model chose, so private ranges and the cloud's metadata address are closed to it. Core's outgoing traffic stays open because its plugins and MCP servers may be anywhere. Restrict it with your own policy if you know the destinations.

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

If your cluster gives pods or nodes public or global IPv6 addresses, list those ranges in `networkPolicy.workerEgressExcept` so workers can't reach them:

```yaml
networkPolicy:
  workerEgressExcept:
    - 2001:db8:1234::/48
```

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
- **A worker pool.** Replace its token in `TANUKI_RUNTIMES` and in the worker's Secret, then restart both.
- **A direct MCP client.** Remove or replace its entry in `TANUKI_MCP_GRANTS` and restart Core.
- **Stored credentials.** If the database or `TANUKI_SECRET_KEY` may have leaked, first replace the credentials at each connected service. Then change the key, restart Core and enter the new credentials. Core can't read anything sealed with the old key.

## Workers

Register the [worker pools](../../plugins/harnesses/remote/README.md) in Core through `TANUKI_RUNTIMES`, taken from an existing Secret because it holds their tokens:

```yaml
env:
  - name: TANUKI_RUNTIMES
    valueFrom:
      secretKeyRef:
        name: tanuki-runtimes
        key: runtimes
```

The Helm chart accepts independent worker deployments, each with a dedicated image, existing token Secret and optional service account. The Secret must have a `token` key matching that pool. Workers receive no core database configuration. Publish the worker routes over a trusted HTTPS path that supports long polling. Allow the worker to reach core through your ingress and [network policy](#network-policies).

```yaml
workers:
  - name: assistants
    image: registry.example/tanuki-runtime:1
    harness: pydantic-ai
    runtimeName: research
    replicas: 2
    url: https://core.example
    secretName: assistants-worker
    models: ["my-model-id"]
    placement:
      environment: local
      workspace: code_interpreter
      offline: true
```

The worker's `name` labels the Kubernetes deployment. Set `runtimeName` to match the runtime's name in Core. For example, this worker accepts turns for `research:my-model-id`. When omitted, the worker uses `bedrock`, `claude` or `codex` according to its harness. Give each separately named runtime its own token Secret.

Set `harness: pydantic-ai` and `placement.environment: agentcore` to connect the worker to AgentCore Runtime. Supply `TANUKI_WORKER_RUNTIME_ARN` through the worker's `env`. Deploy the [host](../../crates/worker/README.md#agentcore-runtime) separately with a portable harness and matching workspace. Claude and Codex require local execution and local workspaces.

Set `command` for an image whose worker isn't called `tanuki-worker`, and `nodeSelector`, `tolerations` or `affinity` to choose the worker's nodes. The values of the same name at the top level apply to Core only.

Build the worker image with the matching Cargo features. Use a separate existing volume named by `claimName` for each native account. Keep a single replica for native clients or persistent local directories. Scale independent `pydantic-ai` workers with disposable workspaces. Administrative controls are on the bot profile for the selected runtime. Each process has one slot. Drain stops new claims and leaves the current turn running. Wait for it to finish before upgrading. SIGTERM also stops polling after the current request. Set `gracePeriod` above the longest turn plus the claim timeout.

Requests and limits have defaults. Core with twelve plugins used 13 MiB idle and 47 MiB under four growing conversations and constant dashboard requests. The browser's driver adds about 75 MiB once a bot opens a page. A worker used 4 MiB idle and 39 MiB during turns. PostgreSQL used about 200 MiB. The 1 GiB limits leave room for transfers, which are held in memory. In Core, files share a [budget](../../plugins/harnesses/remote/README.md) of 256 MiB, so raise its limit together with `TANUKI_RUNTIME_TRANSFER_BYTES`. There is no CPU limit, so a burst isn't throttled. Set `workers[].resources` to replace `workerResources` for one deployment. A worker with a local workspace also runs the bot's commands, so give it what they need.

On SIGTERM Core waits for claimed turns before it stops. Keep `lifecycle.terminationGracePeriodSeconds` at 600 or more. Workers must be able to reach the terminating pod during that time, so check that your ingress keeps routing to it. If they can't, `pydantic-ai` turns [resume](../../plugins/harnesses/remote/README.md#recovery) on the new pod, but Claude Code and Codex turns fail. Drain those workers before you replace Core.

Worker registrations and controls are local to the running core process. Revoking a registration invalidates its live lease. To remove access permanently rotate that pool's secret and restart core after draining. For personal workers, keep access to the deployment and connected channels limited to the account owner. Never provision a personal login into a shared worker image.
