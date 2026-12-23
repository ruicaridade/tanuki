CREATE TABLE IF NOT EXISTS browser_sessions (
    session_id varchar(100) NOT NULL,
    bot_id uuid NOT NULL,
    browser_id varchar(100) NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_browser_sessions PRIMARY KEY (session_id)
);

CREATE INDEX IF NOT EXISTS ix_browser_sessions_bot_id ON browser_sessions (bot_id);
