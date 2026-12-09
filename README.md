# Tanuki

Tanuki runs AI bots with PydanticAI. Models and the sandbox bots run code in come from plugins; this repository ships plugins for Amazon Bedrock and AgentCore Code Interpreter. Without a sandbox plugin, bots' shell and file tools run directly on the host. Each bot is a row in Tanuki's database, and its memory plugin keeps every conversation's transcript in Postgres for bots to search. The built-in `geppetto` bot creates bots through conversation. Tanuki records what happens as events and lets bots subscribe to them, with Slack as the first plugin.

## Setup

Install [uv](https://docs.astral.sh/uv/), [Node.js](https://nodejs.org/) and Docker, configure AWS credentials for the AWS plugins, then:

```sh
make setup
make db
make infra
```

`make infra` deploys the event archive bucket and the IAM policy Tanuki needs; without `TANUKI_ARCHIVE_BUCKET`, Tanuki keeps every event in Postgres. Set `TANUKI_ARCHIVE_BUCKET` in `.env` to the `ArchiveBucketName` it prints and attach `TanukiPolicyArn` to the identity Tanuki runs as.

Installed as a package, the plugins' dependencies are extras: `tanuki[bedrock,code-interpreter,browser]`.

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

Tanuki listens on <http://127.0.0.1:7434>. Talk to `geppetto`:

```sh
curl -X POST http://127.0.0.1:7434/bots/geppetto/messages -H 'Content-Type: application/json' -d '{"text": "I need a bot that reviews launch invites"}'
```

On Kubernetes:

```sh
helm install tanuki charts/tanuki --set archiveBucket=<archive-bucket-name>
```
