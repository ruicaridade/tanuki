CREATE TABLE IF NOT EXISTS imessage_bots (
    bot_id uuid NOT NULL,
    connection_id uuid NOT NULL,
    project_id varchar(64),
    destination_id varchar(64),
    secret_sealed text,
    problem text,
    updated_at timestamptz NOT NULL,
    CONSTRAINT pk_imessage_bots PRIMARY KEY (bot_id),
    CONSTRAINT uq_imessage_bots_project_id UNIQUE (project_id)
);

CREATE INDEX IF NOT EXISTS ix_imessage_bots_connection_id ON imessage_bots (connection_id);

CREATE TABLE IF NOT EXISTS imessage_accounts (
    handle varchar(254) NOT NULL,
    user_id uuid NOT NULL,
    linked_at timestamptz NOT NULL,
    CONSTRAINT pk_imessage_accounts PRIMARY KEY (handle)
);

CREATE INDEX IF NOT EXISTS ix_imessage_accounts_user_id ON imessage_accounts (user_id);

CREATE TABLE IF NOT EXISTS imessage_links (
    user_id uuid NOT NULL,
    digest varchar(64) NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT pk_imessage_links PRIMARY KEY (user_id),
    CONSTRAINT uq_imessage_links_digest UNIQUE (digest)
);
