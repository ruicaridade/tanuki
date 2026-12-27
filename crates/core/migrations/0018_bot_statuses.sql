CREATE TABLE bot_statuses (
    bot_id uuid NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    memory_actor_id text NOT NULL,
    conversation_key text NOT NULL,
    text text NOT NULL,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (bot_id, memory_actor_id)
);
