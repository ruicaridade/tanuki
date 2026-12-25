CREATE TABLE offered_models (
    runtime text NOT NULL,
    pool text NOT NULL,
    models jsonb NOT NULL,
    offered_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (runtime, pool)
);
