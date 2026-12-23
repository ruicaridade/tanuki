CREATE TABLE turn_activities (
    request_id uuid NOT NULL,
    activity jsonb NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_turn_activities PRIMARY KEY (request_id)
);

CREATE INDEX ix_turn_activities_updated_at ON turn_activities (updated_at);
