CREATE TABLE computers_viewers (
    id uuid PRIMARY KEY,
    bot_id uuid NOT NULL,
    user_id uuid NOT NULL,
    ticket text NOT NULL UNIQUE,
    opened boolean NOT NULL DEFAULT false,
    until timestamptz NOT NULL
);

CREATE INDEX ix_computers_viewers_bot_id ON computers_viewers (bot_id, until);

CREATE TABLE computers_control (
    bot_id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    viewer_id uuid NOT NULL,
    until timestamptz NOT NULL,
    returned boolean NOT NULL DEFAULT false
);

CREATE TABLE computers_help (
    id uuid PRIMARY KEY,
    bot_id uuid NOT NULL,
    turn_id uuid NOT NULL UNIQUE,
    workflow_id text NOT NULL,
    reason text NOT NULL,
    state text NOT NULL DEFAULT 'WAITING',
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX ix_computers_help_bot_id ON computers_help (bot_id, state);
