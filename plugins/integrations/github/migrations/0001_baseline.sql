CREATE TABLE IF NOT EXISTS github_setups (
    bot_id uuid NOT NULL,
    id uuid NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_github_setups PRIMARY KEY (bot_id)
);
