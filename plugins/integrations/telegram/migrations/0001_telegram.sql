CREATE TABLE IF NOT EXISTS telegram_bots (
    bot_id uuid NOT NULL,
    connection_id uuid NOT NULL,
    telegram_id bigint,
    username varchar(64),
    problem text,
    updated_at timestamptz NOT NULL,
    CONSTRAINT pk_telegram_bots PRIMARY KEY (bot_id),
    CONSTRAINT uq_telegram_bots_telegram_id UNIQUE (telegram_id)
);

CREATE INDEX IF NOT EXISTS ix_telegram_bots_connection_id ON telegram_bots (connection_id);

CREATE TABLE IF NOT EXISTS telegram_accounts (
    telegram_id bigint NOT NULL,
    user_id uuid NOT NULL,
    name text NOT NULL,
    linked_at timestamptz NOT NULL,
    CONSTRAINT pk_telegram_accounts PRIMARY KEY (telegram_id)
);

CREATE INDEX IF NOT EXISTS ix_telegram_accounts_user_id ON telegram_accounts (user_id);

CREATE TABLE IF NOT EXISTS telegram_links (
    user_id uuid NOT NULL,
    digest varchar(64) NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT pk_telegram_links PRIMARY KEY (user_id),
    CONSTRAINT uq_telegram_links_digest UNIQUE (digest)
);
