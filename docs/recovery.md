# Events and recovery

Tanuki runs one worker inside the API process. A Postgres transaction stores each event, its matching reactions and the DBOS jobs that run them. Keep a plugin's name and each hook's explicit `name` stable across deploys. Register each event class in `Plugin.events`. The application rejects conflicting event types, hooks and schedules at startup.

Ordinary hooks commit their database changes with the DBOS checkpoint. A turn can take longer. Tanuki runs its tools sequentially and checkpoints model responses, tool results and decisions about which messages joined the turn. A completed tool's effects survive a later failure of the turn. A model request interrupted before its response was saved may be billed again.

Tools that only read or change Tanuki rows can declare `external_write=False`. Tools that write elsewhere get an operation ID before dispatch. Hooks that make a non-idempotent call should opt into the same protection with `external_write=True`. Use the ID with providers that accept client identifiers. For example, the Linear plugin uses it as the issue or comment ID. If a worker stops between reservation and confirmation, check the provider before resubmitting anything.

## Handling failures

1. As an administrator, call `GET /hook-failures?limit=50`. Pass the last failure's `id` as `before` for the next page. Inspect the hook, event ID, exception type, attempt count and any operation ID.
2. After fixing the cause of an ordinary failure, call `POST /hook-failures/{id}/retry`. This enqueues just the failed hook on its original queue and partition. A retry joins the back of the queue.
3. For a finished turn, an uncertain external write or a removed hook, retry returns HTTP 409. Reconcile the outcome, then call `POST /hook-failures/{id}/resolve`. Resolution releases retained checkpoints and records the administrator's decision. Send a new message if the bot still needs to act.

The S3 plugin keeps a correlation chain in Postgres while any reaction is pending or failed. It writes each archived event to a deterministic object name with a conditional create. Deduplication keys remain in Postgres after archival and grow with the event count. The migration can backfill keys only for events still in Postgres.

## Upgrading and checking

Stop the old worker before applying the migration. The Helm deployment uses a single replica and an init container for migrations. If upgrading from the pre-DBOS queue, drain pending and running invocations first. Existing DBOS jobs retain their original workflow name. Drain in-flight turns and external writes before this first upgrade because older workers did not record their intermediate effects.

Run `make check` with Docker available. It starts a disposable Postgres instance, checks migrations and runs the workflow tests with a local model. Set `TANUKI_CHECK_DATABASE_URL` only for a dedicated disposable database. Tests start real DBOS workers and deliberately terminate some of them.
