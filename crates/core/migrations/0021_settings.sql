CREATE TABLE settings (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    bots_per_person integer CHECK (bots_per_person >= 0),
    default_hourly_requests integer CHECK (default_hourly_requests > 0),
    default_daily_usd numeric CHECK (default_daily_usd > 0),
    daily_usd numeric CHECK (daily_usd > 0)
);

INSERT INTO settings DEFAULT VALUES;

CREATE TABLE added_plugins (
    name text PRIMARY KEY,
    added_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE added_mcp_servers (
    name text PRIMARY KEY,
    deployment jsonb NOT NULL,
    added_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
