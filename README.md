# Tanuki

Tanuki runs AI bots on Amazon Bedrock AgentCore. Each bot is a row in Tanuki's database backed by an AgentCore harness that Tanuki creates and updates. The built-in `builder` bot creates bots through conversation. Bots save the corrections people give them as instructions and consolidate them every night in a dream job (`make dream`, or the chart's CronJob). Tanuki also receives external events and relays messages between bots.

## Setup

Install [uv](https://docs.astral.sh/uv/), [Node.js](https://nodejs.org/) and Docker, configure AWS credentials, then:

```sh
make setup
make db
make infra
```

`make infra` deploys the harness execution role and the IAM policy Tanuki needs. Set `TANUKI_HARNESS_ROLE_ARN` in `.env` to the `HarnessRoleArn` it prints, and attach `TanukiPolicyArn` to the identity Tanuki runs as.

## Build

```sh
make build
make images
```

## Run

```sh
make migrate
make sync
make run
make worker
```

Tanuki listens on <http://127.0.0.1:7434>, and the worker answers the Slack messages it receives. Once `GET /bots/builder` reports `ready`, talk to it:

```sh
curl -X POST http://127.0.0.1:7434/bots/builder/messages -H 'Content-Type: application/json' -d '{"text": "I need a bot that reviews launch invites"}'
```

On Kubernetes:

```sh
helm install tanuki charts/tanuki --set-json 'env=[{"name":"TANUKI_HARNESS_ROLE_ARN","value":"<harness-role-arn>"}]'
```
