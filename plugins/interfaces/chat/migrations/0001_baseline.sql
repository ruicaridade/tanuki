CREATE TABLE IF NOT EXISTS chat_threads (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    bot_id uuid NOT NULL,
    title varchar(100) NOT NULL,
    archived boolean NOT NULL,
    last_message_id uuid NOT NULL,
    updated_at timestamptz NOT NULL,
    status varchar(11) NOT NULL,
    CONSTRAINT pk_chat_threads PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS ix_chat_threads_active_time ON chat_threads (updated_at) WHERE (archived IS FALSE);
CREATE INDEX IF NOT EXISTS ix_chat_threads_bot_id ON chat_threads (bot_id);
CREATE INDEX IF NOT EXISTS ix_chat_threads_inbox ON chat_threads (user_id, archived, last_message_id);
