CREATE TABLE IF NOT EXISTS outcome_expectations (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    memory_actor_id varchar NOT NULL,
    request_id uuid NOT NULL,
    subject varchar NOT NULL,
    expectation varchar NOT NULL,
    evaluate_after timestamptz,
    created_at timestamptz NOT NULL,
    CONSTRAINT pk_outcome_expectations PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS ix_outcome_expectations_request_id ON outcome_expectations (request_id);
CREATE INDEX IF NOT EXISTS ix_outcome_visibility ON outcome_expectations (bot_id, memory_actor_id, created_at);

CREATE TABLE IF NOT EXISTS outcome_observations (
    id uuid NOT NULL,
    outcome_id uuid NOT NULL,
    source varchar NOT NULL,
    source_id uuid NOT NULL,
    result varchar NOT NULL,
    observation varchar NOT NULL,
    evidence text[] NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT pk_outcome_observations PRIMARY KEY (id),
    CONSTRAINT fk_outcome_observations_outcome_id_outcome_expectations FOREIGN KEY (outcome_id) REFERENCES outcome_expectations(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_outcome_observations_outcome_id ON outcome_observations (outcome_id);
