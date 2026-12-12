# Google Drive notifications

Drive tools work without notifications. To let bots subscribe to changes, configure a dedicated Google Cloud Pub/Sub topic and authenticated push subscription for each Drive connection.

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

Expose only the exact integration path `/events/google_drive` on the public API host. When using the bundled Ingress, add `google_drive` to `ingress.eventPlugins`. Keep the dashboard and management routes private. A push must identify exactly one configured subscription and carry a Google-signed token for its audience and verified service account.

## Verify delivery

Ask a connected bot to watch one folder. Have it check the watch status, then add a file from a different account. Confirm one turn runs and the requested result reaches the agreed destination. A folder watch covers direct children. Drive events have no automatic reply destination.

Tanuki combines active subscriptions per target on the connection. Google allows [one subscription per authorizing user, app and target](https://developers.google.com/workspace/events/reference/rest/v1/subscriptions). Use the same connection for bots watching the same target under that identity.

Tanuki checks watches at startup, hourly, on subscription changes and on lifecycle notifications. Check `/hook-failures` for failed syncs. Before retiring a connection, remove its subscriptions and allow the sync to finish while the credential is still available.
