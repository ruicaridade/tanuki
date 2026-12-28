CREATE TABLE IF NOT EXISTS memory_messages (
    id uuid NOT NULL,
    session_id varchar(100) NOT NULL,
    bot_id uuid NOT NULL,
    memory_actor_id varchar(100) NOT NULL,
    "position" integer NOT NULL,
    role varchar(16) NOT NULL,
    text text NOT NULL,
    message jsonb NOT NULL,
    search tsvector GENERATED ALWAYS AS (to_tsvector('english'::regconfig, text)) STORED NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    reply_to_request_id uuid,
    CONSTRAINT pk_memory_messages PRIMARY KEY (id),
    CONSTRAINT uq_memory_messages_reply_to_request_id UNIQUE (reply_to_request_id),
    CONSTRAINT uq_memory_messages_session_id UNIQUE (session_id, "position")
);

CREATE INDEX IF NOT EXISTS ix_memory_messages_bot_id_memory_actor_id ON memory_messages (bot_id, memory_actor_id);
CREATE INDEX IF NOT EXISTS ix_memory_messages_search ON memory_messages USING gin (search);

CREATE TABLE IF NOT EXISTS memory_reactions (
    id uuid NOT NULL,
    message_id uuid NOT NULL,
    actor_id varchar NOT NULL,
    emoji varchar NOT NULL,
    added boolean NOT NULL,
    occurred_at timestamptz NOT NULL,
    CONSTRAINT pk_memory_reactions PRIMARY KEY (id),
    CONSTRAINT fk_memory_reactions_message_id_memory_messages FOREIGN KEY (message_id) REFERENCES memory_messages(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_memory_reactions_emoji_message ON memory_reactions (emoji, message_id);
CREATE INDEX IF NOT EXISTS ix_memory_reactions_message_id ON memory_reactions (message_id);
