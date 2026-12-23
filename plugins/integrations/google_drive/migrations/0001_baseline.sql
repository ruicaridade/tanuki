CREATE TABLE IF NOT EXISTS google_drive_snapshots (
    connection_id uuid NOT NULL,
    target_id varchar(200) NOT NULL,
    checked_at timestamptz NOT NULL,
    subscription_ids uuid[] NOT NULL,
    files jsonb NOT NULL,
    CONSTRAINT pk_google_drive_snapshots PRIMARY KEY (connection_id, target_id)
);
