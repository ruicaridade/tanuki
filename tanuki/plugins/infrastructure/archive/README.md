# Event archive

Install `tanuki[archive]` and register `S3ArchivePlugin(bucket=...)` in your application. The worker needs write access to the bucket.

Every hour the plugin copies eligible events older than 30 days to S3 and removes the archived records from the event store. Set `TANUKI_ARCHIVE_AFTER_DAYS` to change the retention period. See [archive settings](settings.py) for region, endpoint and batch limits.
