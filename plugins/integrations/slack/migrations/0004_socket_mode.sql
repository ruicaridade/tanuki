ALTER TABLE slack_apps ADD COLUMN app_token_sealed text;
ALTER TABLE slack_apps ADD COLUMN socket_mode boolean NOT NULL DEFAULT false;
ALTER TABLE slack_apps ADD COLUMN connected_at timestamptz;
ALTER TABLE slack_apps ADD COLUMN connection_error text;
ALTER TABLE slack_apps ADD COLUMN needs_person_since timestamptz;
ALTER TABLE slack_apps ADD COLUMN disconnection_reported boolean NOT NULL DEFAULT false;

CREATE TABLE slack_received_events (
    id bigint GENERATED ALWAYS AS IDENTITY,
    key text NOT NULL,
    event json NOT NULL,
    CONSTRAINT pk_slack_received_events PRIMARY KEY (id),
    CONSTRAINT uq_slack_received_events_key UNIQUE (key)
);
