# Event archive

List `archive` in `TANUKI_PLUGINS` and name the bucket in `TANUKI_ARCHIVE_BUCKET`. Core needs AWS credentials that may write to the bucket.

Every hour the plugin copies eligible events older than 30 days to S3 and removes them from the event log. Each event becomes one compressed JSON line at `events/date=<day>/type=<event>/<id>.jsonl.gz`. A repeated run never overwrites a stored event.

Set `TANUKI_ARCHIVE_AFTER_DAYS` to change the retention period. See [archive settings](src/settings.rs) for the region, endpoint and batch limits.
