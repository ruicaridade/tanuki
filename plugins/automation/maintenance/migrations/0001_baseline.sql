CREATE TABLE IF NOT EXISTS workflow_recovery (
    workflow_id uuid NOT NULL,
    event_id uuid NOT NULL,
    CONSTRAINT pk_workflow_recovery PRIMARY KEY (workflow_id)
);
