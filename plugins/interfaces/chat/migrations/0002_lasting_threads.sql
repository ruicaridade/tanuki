ALTER TABLE chat_threads ALTER COLUMN user_id DROP NOT NULL;
ALTER TABLE chat_threads ALTER COLUMN title DROP NOT NULL;
ALTER TABLE chat_threads ALTER COLUMN last_message_id DROP NOT NULL;
ALTER TABLE chat_threads DROP COLUMN IF EXISTS archived;
ALTER TABLE chat_threads ADD COLUMN IF NOT EXISTS team_id uuid;
ALTER TABLE chat_threads ADD COLUMN IF NOT EXISTS previous boolean NOT NULL DEFAULT true;
ALTER TABLE chat_threads ALTER COLUMN previous DROP DEFAULT;

CREATE UNIQUE INDEX IF NOT EXISTS ix_chat_threads_place ON chat_threads (bot_id, team_id, user_id)
    NULLS NOT DISTINCT WHERE (NOT previous);
CREATE INDEX IF NOT EXISTS ix_chat_threads_previous ON chat_threads (user_id, bot_id, last_message_id)
    WHERE previous;
CREATE INDEX IF NOT EXISTS ix_chat_threads_team_id ON chat_threads (team_id);

CREATE TABLE IF NOT EXISTS chat_sessions (
    id uuid NOT NULL,
    thread_id uuid NOT NULL,
    started_at timestamptz NOT NULL,
    CONSTRAINT pk_chat_sessions PRIMARY KEY (id),
    CONSTRAINT fk_chat_sessions_thread_id FOREIGN KEY (thread_id) REFERENCES chat_threads (id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_chat_sessions_thread_id ON chat_sessions (thread_id, started_at);

INSERT INTO chat_sessions (id, thread_id, started_at)
SELECT id, id, updated_at FROM chat_threads WHERE previous
ON CONFLICT (id) DO NOTHING;
