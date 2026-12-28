CREATE TABLE remote_accounts (
    runtime text NOT NULL,
    bot_id uuid NOT NULL,
    id uuid NOT NULL UNIQUE,
    state text NOT NULL DEFAULT 'REQUESTED',
    method text,
    link text,
    code text,
    wants_code boolean NOT NULL DEFAULT false,
    answer text,
    problem text,
    changed_at timestamptz NOT NULL DEFAULT now(),
    seen_at timestamptz,
    PRIMARY KEY (runtime, bot_id)
);
