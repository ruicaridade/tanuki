# Tanuki

Tanuki lets teams create AI bots by describing what they need in Slack or through the API. Bots can react to events, work with tools like GitHub and Linear through plugins, and resume interrupted tasks.

## Setup

Install [uv](https://docs.astral.sh/uv/), Node.js and Docker. Configure AWS credentials for Bedrock, then run `make setup` to install dependencies and create `.env`.

## Deploy to Amazon EKS

Configure the AWS CLI and Helm for your cluster. Set `CLUSTER` to its name. For upgrades, read the [migration notes](docs/recovery.md#upgrading-and-checking).

```sh
make infra CLUSTER="$CLUSTER"
make push
```

Create `values.yaml` using the [chart defaults](charts/tanuki/values.yaml). Set `image.repository` to the `RepositoryUri` output from `make infra`, then set `oidc.issuer`, `oidc.audience`, `adminEmails` and `publicUrl`.

```sh
helm upgrade --install tanuki charts/tanuki -n tanuki --create-namespace \
  -f values.yaml --set-string image.tag="$(git rev-parse --short HEAD)"
```

## Development

In `.env`, fill in the OIDC issuer and audience, admin emails, a random secret key and the local URL (`http://127.0.0.1:7434`).

```sh
make db
make migrate
make run
```

Run `make check` with Docker and Helm installed.
