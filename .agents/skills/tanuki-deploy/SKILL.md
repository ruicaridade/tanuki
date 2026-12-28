---
name: tanuki-deploy
description: Plan, install, upgrade or verify Tanuki on a target host.
---

# Deploy Tanuki

Identify the host, target revision and requested outcome. For a plan, describe how the host will meet each requirement and how to verify it.

## Derive the runtime requirements

- Follow the consuming application's launch command to its binary. Check which plugins it links, which of them `TANUKI_PLUGINS`, `TANUKI_MORE_PLUGINS` and the dashboard's settings enable and which revision of the `tanuki-core` crate it builds. The default binaries, `tanuki` and `tanuki-worker`, are in `crates/server`, which always links `crates/features` and has one Cargo feature for each integration and model provider. Check which model providers the worker links and which one `TANUKI_WORKER_PROVIDER` picks. For source builds, check `cargo xtask build` for the dashboard assets the binary embeds.
- Read `crates/tanuki/src/settings.rs` and the settings each enabled plugin reads in `load` and `start`. Separate startup requirements from credentials needed only for specific features. `TANUKI_SECRET_KEY` seals stored credentials, as `crates/tanuki/src/secrets.rs` shows, and must survive replacement.
- Trace Core's startup and shutdown through `crates/core/src/app.rs` and `crates/core/src/engine/execution.rs`. Check how many processes the host starts and whether old and new workers overlap during a rollout.

## Map requirements to the host

For one server or a laptop without a cluster, use the [installer](../../../deploy/compose/README.md). It runs everything with Docker Compose, with sign-in and HTTPS, and upgrades and restores what it installed. Pass `--email`, `--address`, `--version` and `--yes` to run it unattended, and `--behind-proxy` when something already uses ports 80 and 443. It publishes the dashboard behind the built-in sign-in's password, so ask before you run it on a public server. Put everything the deployment needs in [the person's own folder](../../../deploy/compose/README.md#your-folder) and run `tanuki apply`. Never edit the files beside that program. If it finds an installation in k3s from an earlier installer, it stops and prints the command that upgrades it there.

For any other cluster, prefer the [published chart and images](../../../deploy/helm/tanuki/README.md#install) of a release, at a fixed version. Build [your own images](../../../deploy/helm/tanuki/README.md#build-your-own-images) only for code of Tanuki that isn't released.

On both, skills, MCP servers, plugins and model providers that someone wrote for this deployment go into [a folder of their own](../../../examples/folder/README.md), never into this repository or a fork. Skills and MCP servers need no build. Plugins do, and have to be built again before each upgrade.

Identify what provides persistent storage, secrets, process supervision, migrations and traffic routing. `tanuki migrate` applies Core's migrations and every enabled plugin's. For a VM, check the service manager's restart behaviour. For a managed container, check scaling and replacement settings. For Kubernetes, compare the templates of the chart version you install with the target values.

Decide who signs people in: an identity provider the deployment already has, or the chart's [built-in sign-in](../../../deploy/helm/tanuki/README.md#sign-in) for a few people. The chart generates its secrets, worker tokens and passwords once and [keeps them across upgrades](../../../deploy/helm/tanuki/README.md#secrets), which needs a live cluster. For GitOps or `helm template`, supply them yourself.

Bots run commands only on [computers](../../../crates/features/computers/README.md), which an [adapter](../../../crates/adapter/README.md) runs. On a server with Docker, check [which isolation it offers](../../../crates/docker/README.md#isolation), and that a computer reaches no address of the server or its network. In [a cluster](../../../deploy/helm/tanuki/README.md#computers), check that it enforces network policies, which RuntimeClasses it has and whether bots ask for more isolation than those give. Check where the storage class keeps its volumes, and that `awakeLimit` times the memory limit fits the nodes. List the nodes' public addresses in [`nodeAddresses`](../../../deploy/helm/tanuki/README.md#network), and check from inside a computer that it can't reach them.

Derive required external routes from enabled integrations and their callback or ingress handlers. Keep other routes private unless explicitly requested. For a host on the internet, work through the [checklist](../../../deploy/helm/tanuki/README.md#exposing-tanuki-to-the-internet).

## Upgrade and verify

For an installation made with the installer, run it again with the new `--version`. It saves the database first and prints the command that goes back. For a cluster, pass the same `--context`. Otherwise [save the database](../../../deploy/helm/tanuki/README.md#back-up-and-restore) yourself.

For upgrades, inspect new files in `crates/core/migrations` and in the `migrations` folder of each enabled plugin. Drain pending work before removing its queue or changing how in-flight writes are tracked. Stop the old Core replica before migrating. The startup probe fails only when a migration is missing, so before planning an image rollback, check that the previous release can work with the upgraded schema.

For a live release, compare the running revision with the intended artifact. Run the probes defined in `crates/core/src/routers/health.rs` and interpret them using `crates/core/src/services/health.rs`. Have a bot run a command to prove that its computer starts, and look at the Computers page. Report failures and unverified checks. Distinguish application health from any integration behaviour verified separately.
