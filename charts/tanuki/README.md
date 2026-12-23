# Deploying Tanuki workers

Keep core at one replica. Register the [worker pools](../../plugins/harnesses/remote/README.md) in Core through `TANUKI_RUNTIMES`, taken from an existing Secret because it holds their tokens:

```yaml
env:
  - name: TANUKI_RUNTIMES
    valueFrom:
      secretKeyRef:
        name: tanuki-runtimes
        key: runtimes
```

The Helm chart accepts independent worker deployments, each with a dedicated image, existing token Secret and optional service account. The Secret must have a `token` key matching that pool. Workers receive no core database configuration. Publish the worker routes over a trusted HTTPS path that supports long polling. Allow the worker to reach core through your ingress and network policy.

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

Build the worker image with the matching Cargo features. Use a separate existing volume named by `claimName` for each native account. Keep a single replica for native clients or persistent local directories. Scale independent `pydantic-ai` workers with disposable workspaces. Administrative controls are on the bot profile for the selected runtime. Each process has one slot. Drain stops new claims and leaves the current turn running. Wait for it to finish before upgrading. SIGTERM also stops polling after the current request. Set `gracePeriod` above the longest turn plus the claim timeout.

Requests and limits have defaults. Core with twelve plugins used 13 MiB idle and 47 MiB under four growing conversations and constant dashboard requests. The browser's driver adds about 75 MiB once a bot opens a page. A worker used 4 MiB idle and 39 MiB during turns. PostgreSQL used about 200 MiB. The 1 GiB limits leave room for transfers, which are held in memory. In Core they share a [budget](../../plugins/harnesses/remote/README.md) of 256 MiB, so raise its limit together with `TANUKI_RUNTIME_TRANSFER_BYTES`. There is no CPU limit, so a burst isn't throttled. Set `workers[].resources` to replace `workerResources` for one deployment. A worker with a local workspace also runs the bot's commands, so give it what they need.

On SIGTERM Core waits for claimed turns before it stops. Keep `lifecycle.terminationGracePeriodSeconds` at 600 or more. Workers must be able to reach the terminating pod during that time, so check that your ingress keeps routing to it. If they can't, `pydantic-ai` turns [resume](../../plugins/harnesses/remote/README.md#recovery) on the new pod, but Claude Code and Codex turns fail. Drain those workers before you replace Core.

Worker registrations and controls are local to the running core process. Revoking a registration invalidates its live lease. To remove access permanently rotate that pool's secret and restart core after draining. For personal workers, keep access to the deployment and connected channels limited to the account owner. Never provision a personal login into a shared worker image.
