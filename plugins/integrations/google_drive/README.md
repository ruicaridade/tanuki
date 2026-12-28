# Google Drive

Turn Google Drive on in the dashboard, or list `google_drive` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program). It lets bots search, read and comment on Google Drive through a service account, move files to and from their workspace, and start workflows when files change. A connection holds the service account key, an optional delegated `subject`, `read_only` and the push settings. Each bot chooses the shared drives it may use.

[`plugin.json`](plugin.json) lists the tools, the events and the settings of a connection and a bot. The service account key goes only to Google's own endpoints, and the client follows no redirects.

## Documents

Bots read Google Docs, Sheets and Slides, Word, Excel and PowerPoint files, PDFs and plain text as marked-up text with comments and suggestions. Parsing runs on blocking threads, four documents at a time. Every document is treated as untrusted:

| Limit | Value |
| --- | --- |
| Download | 50 MB |
| Parsed document | 25 MB |
| Upload | 100 MB |
| Text of a PDF | 50 MB |
| Unpacked Office file | 200 MB, 50 MB for one part |
| Text in one answer | 40,000 characters |
| Comments in one answer | 200 |

An Office file with a document type declaration is refused, so no external entity is ever resolved. So is one whose XML nests more than 256 levels deep or puts more than 256 attributes on an element. `edit_word_copy` edits files of up to 50 MB unpacked and checks the result by reading it again.

## File polling

By default, Tanuki checks watched files and folders every minute with the connection’s Drive credentials. Enable the Drive API and share the target with the service account. Assign the connection to a bot and allow the relevant shared drive. Leave the delegated user and push settings empty to use the service account directly.

Choose a folder in a file-created or file-moved workflow. Use both triggers to catch uploads and existing files moved into the folder. Watches cover direct children. File moves, renames and edits can also target an individual file. Keep generated output outside watched folders.

The first successful scan records existing files without triggering a run. Check for ACTIVE with `list_google_drive_watches`. Subsequent scans compare metadata against the last complete scan, including after restarts. A new arrival counts as created when its Drive creation time is at or after the previous scan and moved otherwise. A changed modification time counts as an edit when the name and parent are unchanged. Polling can miss transient changes between scans. The model runs only for matching subscriptions.

## Optional Google Workspace push delivery

Use push for comment, reply, approval and permission events, or when you need Google’s event classification. Configuring push replaces polling for that connection. Configure a dedicated Google Cloud Pub/Sub topic and authenticated push subscription for each Drive connection.

1. In the credential's Google Cloud project, enable the Drive, Workspace Events and Pub/Sub APIs. Configure the connection's `subject` to act as a Workspace user with access to the targets through domain-wide delegation. Use the existing `drive.readonly` or `drive` scope.
2. [Create the topic](https://developers.google.com/workspace/events/guides/create-subscription) and grant Pub/Sub Publisher to `drive-api-event-push@system.gserviceaccount.com`. Restrict publishing to that identity. Tanuki manages the Drive watches pointed at this topic, including removing unused watches.
3. Create a [wrapped, authenticated push subscription](https://docs.cloud.google.com/pubsub/docs/authenticate-push-subscriptions) to `https://YOUR_HOST/events/google_drive`. Choose a dedicated push service account and set the audience to that URL.
4. Add `notifications` to the connection settings. The service account here identifies the push sender. Keep the connection's Drive credentials and each bot's shared drive restrictions in place.

```json
{
  "notifications": {
    "topic": "projects/PROJECT/topics/tanuki-drive",
    "subscription": "projects/PROJECT/subscriptions/tanuki-drive-push",
    "service_account": "tanuki-push@PROJECT.iam.gserviceaccount.com",
    "audience": "https://YOUR_HOST/events/google_drive"
  }
}
```

Expose only the exact integration path `/events/google_drive` on the public API host. When using the bundled Ingress, add `google_drive` to `ingress.eventPlugins`. Keep the dashboard and management routes private. A push must carry a Google-signed token, which Tanuki checks before reading anything else. It must also identify exactly one configured subscription and match its audience and verified service account.

## Verify delivery

Ask a connected bot to watch one folder. Have it check the watch status, then add a file from a different account. Confirm one turn runs and the requested result reaches the agreed destination. A folder watch covers direct children. Nobody waits for an answer in Drive, so a message about its events needs a channel.

Tanuki combines active subscriptions per target on the connection. Google allows [one subscription per authorizing user, app and target](https://developers.google.com/workspace/events/reference/rest/v1/subscriptions). Use the same connection for bots watching the same target under that identity.

Tanuki checks watches at startup, hourly, on subscription changes and on lifecycle notifications. Check `/hook-failures` for failed syncs. Before retiring a connection, remove its subscriptions and allow the sync to finish while the credential is still available.
