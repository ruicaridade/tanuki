CREATE TABLE computers (
    bot_id uuid PRIMARY KEY,
    state text NOT NULL DEFAULT 'ASLEEP',
    changed_at timestamptz NOT NULL DEFAULT now(),
    requested_at timestamptz,
    used_at timestamptz,
    seen_at timestamptz,
    last_turn_id uuid,
    policy jsonb NOT NULL,
    level text,
    image text,
    address text,
    token text,
    certificate text,
    problem text,
    failed_at timestamptz,
    erasing boolean NOT NULL DEFAULT false,
    disk_used bigint,
    disk_size bigint,
    background integer NOT NULL DEFAULT 0,
    has_agents boolean NOT NULL DEFAULT false,
    updated_at timestamptz
);

CREATE INDEX ix_computers_state ON computers (state, requested_at);

CREATE TABLE computers_uses (
    turn_id uuid PRIMARY KEY,
    bot_id uuid NOT NULL REFERENCES computers (bot_id) ON DELETE CASCADE,
    since timestamptz NOT NULL DEFAULT now(),
    until timestamptz NOT NULL,
    told boolean NOT NULL DEFAULT false
);

CREATE INDEX ix_computers_uses_bot_id ON computers_uses (bot_id, until);

CREATE TABLE computers_logins (
    bot_id uuid NOT NULL,
    agent text NOT NULL,
    credential text,
    job_id uuid,
    changed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (bot_id, agent)
);

DROP TABLE IF EXISTS browser_sessions;
DROP TABLE IF EXISTS tanuki_migrations_browser;
