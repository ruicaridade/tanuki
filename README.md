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

Install the stock application's plugin dependencies with `tanuki[archive,aws,bedrock,browser,code-interpreter,datadog,github,google-drive,linear,oidc,slack]`. A custom application can import `Tanuki` from `tanuki.app` and install just the extras for the plugins it registers.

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

## Events and recovery

Tanuki runs one worker inside the API process. A Postgres transaction stores each event, its matching reactions and the DBOS jobs that run them. Keep a plugin's name and each hook's explicit `name` stable across deploys. Register each event class in `Plugin.events`. The application rejects conflicting event types, hooks and schedules at startup.

Ordinary hooks commit their database changes with the DBOS checkpoint. A turn can take longer. Tanuki runs its tools sequentially and checkpoints model responses, tool results and decisions about which messages joined the turn. A completed tool's effects survive a later failure of the turn. A model request interrupted before its response was saved may be billed again.

Tools that only read or change Tanuki rows can declare `external_write=False`. Tools that write elsewhere get an operation ID before dispatch. Hooks that make a non-idempotent call should opt into the same protection with `external_write=True`. Use the ID with providers that accept client identifiers. For example, the Linear plugin uses it as the issue or comment ID. If a worker stops between reservation and confirmation, check the provider before resubmitting anything.

### Handling failures

1. As an administrator, call `GET /hook-failures?limit=50`. Pass the last failure's `id` as `before` for the next page. Inspect the hook, event ID, exception type, attempt count and any operation ID.
2. After fixing the cause of an ordinary failure, call `POST /hook-failures/{id}/retry`. This enqueues just the failed hook on its original queue and partition. A retry joins the back of the queue.
3. For a finished turn, an uncertain external write or a removed hook, retry returns HTTP 409. Reconcile the outcome, then call `POST /hook-failures/{id}/resolve`. Resolution releases retained checkpoints and records the administrator's decision. Send a new message if the bot still needs to act.

The S3 plugin keeps a correlation chain in Postgres while any reaction is pending or failed. It writes each archived event to a deterministic object name with a conditional create. Deduplication keys remain in Postgres after archival and grow with the event count. The migration can backfill keys only for events still in Postgres.

### Upgrading and checking

Stop the old worker before applying the migration. The Helm deployment uses a single replica and an init container for migrations. If upgrading from the pre-DBOS queue, drain pending and running invocations first. Existing DBOS jobs retain their original workflow name. Drain in-flight turns and external writes before this first upgrade because older workers did not record their intermediate effects.

Run `make check` with Docker available. It starts a disposable Postgres instance, checks migrations and runs the workflow tests with a local model. Set `TANUKI_CHECK_DATABASE_URL` only for a dedicated disposable database. Tests start real DBOS workers and deliberately terminate some of them.
