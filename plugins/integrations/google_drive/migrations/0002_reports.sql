CREATE TABLE google_drive_reports (
    connection_id uuid NOT NULL,
    operation_id uuid NOT NULL,
    events jsonb NOT NULL,
    CONSTRAINT pk_google_drive_reports PRIMARY KEY (connection_id)
);
