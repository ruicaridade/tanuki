---
name: tanuki-deploy
description: Plan, install, upgrade or verify Tanuki on a target host.
---

# Deploy Tanuki

Identify the host, target revision and requested outcome. For a plan, describe how the host will meet each requirement and how to verify it.

## Derive the runtime requirements

- Follow the launch command from `Dockerfile` or the entry point in `pyproject.toml` into `tanuki/main.py` and `tanuki/app.py`. For a source install, compare build stages with `Makefile` to find required assets and dependencies.
- Read `tanuki/lib/settings.py` and the settings loaded by each registered plugin. Separate startup requirements from credentials needed only for specific features. Trace `SecretSeal` construction in `tanuki/lib/dependencies.py` to identify the key that must survive replacement.
- Trace worker startup and shutdown through the application lifespan and `tanuki/lib/execution.py`. Check how many processes the host starts and whether old and new workers overlap during a rollout.

## Map requirements to the host

Identify what provides persistent storage, secrets, process supervision, migrations and traffic routing. For a VM, check the service manager's restart behaviour. For a managed container, check scaling and replacement settings. For Kubernetes, compare `charts/tanuki/templates` with the target values.

Derive required external routes from enabled integrations and their callback or ingress handlers. Keep other routes private unless explicitly requested.

## Upgrade and verify

For upgrades, inspect intervening revisions in `migrations/versions`. Drain pending work before removing its queue or changing how in-flight writes are tracked. Stop the old worker before migrating. Compare the previous release's expected migration heads with the upgraded schema before planning an image rollback.

For a live release, compare the running revision with the intended artifact. Run the probes defined in `tanuki/routers/health.py` and interpret them using `tanuki/services/health.py`. Report failures and unverified checks. Distinguish application health from any integration behaviour verified separately.
