# Tanuki

Tanuki lets teams create AI bots by describing what they need in Slack or through the API. Bots can react to events, work with tools like GitHub and Linear through plugins, and resume interrupted tasks.

## Setup

Install [uv](https://docs.astral.sh/uv/), Node.js 24 and Docker. Run `make setup` to install dependencies and create `.env`. Configure credentials for the [plugins you enable](tanuki/main.py), including a model provider.

## Deploy

Set `IMAGE` to your registry path and tag, then build and push the image. For upgrades, stop the old worker before applying [migrations](migrations/versions).

```sh
docker build -t "$IMAGE" .
docker push "$IMAGE"
```

For Kubernetes, set `image.repository`, `image.tag`, `oidc.issuer`, `oidc.audience`, `adminEmails` and `publicUrl` in [your Helm values](charts/tanuki/values.yaml).

```sh
helm upgrade --install tanuki charts/tanuki -n tanuki --create-namespace -f values.yaml
```

## Development

In `.env`, fill in the OIDC issuer and audience, admin emails, a random secret key and the local URL (`http://127.0.0.1:7434`).

```sh
make db
make migrate
make run
```

Open the [dashboard](tanuki/plugins/dashboard/README.md) at `http://127.0.0.1:7434/plugins/dashboard/`. Run `make check` with Docker and Helm installed.
