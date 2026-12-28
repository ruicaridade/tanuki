CREATE TABLE slack_answered_calls (
    operation_id uuid NOT NULL,
    events jsonb NOT NULL,
    answered_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pk_slack_answered_calls PRIMARY KEY (operation_id)
);

CREATE INDEX ix_slack_answered_calls_answered_at ON slack_answered_calls (answered_at);
