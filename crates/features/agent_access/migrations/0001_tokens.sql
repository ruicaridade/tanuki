CREATE TABLE IF NOT EXISTS agent_access_tokens (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    name varchar(100) NOT NULL,
    digest varchar(64) NOT NULL,
    can_approve boolean NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT pk_agent_access_tokens PRIMARY KEY (id),
    CONSTRAINT uq_agent_access_tokens_digest UNIQUE (digest)
);

CREATE INDEX IF NOT EXISTS ix_agent_access_tokens_user_id ON agent_access_tokens (user_id);
