# Tanuki

Tanuki runs AI bots on Amazon Bedrock AgentCore. Each bot is a row in Tanuki's database backed by an AgentCore harness that Tanuki creates and updates. The built-in `geppetto` bot creates bots through conversation. Tanuki records what happens as events and lets bots subscribe to them, with Slack as the first plugin.

## Setup

Install [uv](https://docs.astral.sh/uv/), [Node.js](https://nodejs.org/) and Docker, configure AWS credentials, then:

```sh
make setup
make db
make infra
```

`make infra` deploys the harness execution role, the event archive and skills buckets and the IAM policy Tanuki needs. Set `TANUKI_HARNESS_ROLE_ARN` in `.env` to the `HarnessRoleArn` it prints, `TANUKI_ARCHIVE_BUCKET` to `ArchiveBucketName` and `TANUKI_SKILLS_BUCKET` to `SkillsBucketName`, and attach `TanukiPolicyArn` to the identity Tanuki runs as.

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

Tanuki listens on <http://127.0.0.1:7434>. Once `GET /bots/geppetto` reports `ready`, talk to it:

```sh
curl -X POST http://127.0.0.1:7434/bots/geppetto/messages -H 'Content-Type: application/json' -d '{"text": "I need a bot that reviews launch invites"}'
```

On Kubernetes:

```sh
helm install tanuki charts/tanuki --set-json 'env=[{"name":"TANUKI_HARNESS_ROLE_ARN","value":"<harness-role-arn>"}]'
```
