# Tanuki

Tanuki lets your team create AI bots by describing them, and work with them in your communication channels.

## Setup

Install [uv](https://docs.astral.sh/uv/), [Node.js](https://nodejs.org/) and Docker, configure AWS credentials for the AWS plugins, then:

```sh
make setup
make db
make infra
```

`make infra` deploys the event archive bucket and the IAM policy Tanuki needs; without `TANUKI_ARCHIVE_BUCKET`, Tanuki keeps every event in Postgres. Set `TANUKI_ARCHIVE_BUCKET` in `.env` to the `ArchiveBucketName` it prints and attach `TanukiPolicyArn` to the identity Tanuki runs as.

Set `TANUKI_OIDC_ISSUER` and `TANUKI_OIDC_AUDIENCE` in `.env` to the OpenID Connect provider that signs the access tokens callers send, and `TANUKI_ADMIN_EMAILS` to a comma-separated list of administrators.

Installed as a package, the plugins' dependencies are extras: `tanuki[aws,bedrock,code-interpreter,browser,oidc,datadog,github,linear]`.

## Build

```sh
make build
make images
```

## Run

```sh
make migrate
make run
```

Tanuki listens on <http://127.0.0.1:7434>. Talk to `geppetto`, then read its reply with the returned `message_id` once `status` is `completed`, and send the returned `session_id` with the next message to continue:

```sh
curl -X POST http://127.0.0.1:7434/bots/geppetto/messages -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"text": "I need a bot that reviews launch invites"}'
curl http://127.0.0.1:7434/bots/geppetto/messages/$MESSAGE_ID -H "Authorization: Bearer $TOKEN"
```

On Kubernetes:

```sh
helm install tanuki charts/tanuki --set archiveBucket=<archive-bucket-name>
```
