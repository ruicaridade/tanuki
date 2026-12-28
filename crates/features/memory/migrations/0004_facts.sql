CREATE TABLE memory_facts (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    user_id uuid NOT NULL,
    memory_actor_id varchar(100) NOT NULL,
    conversation_key text,
    text varchar(500) NOT NULL,
    search tsvector GENERATED ALWAYS AS (to_tsvector('english'::regconfig, text)) STORED NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_memory_facts PRIMARY KEY (id)
);

CREATE INDEX ix_memory_facts_bot_id_user_id ON memory_facts (bot_id, user_id);
CREATE INDEX ix_memory_facts_public_conversation
    ON memory_facts (conversation_key text_pattern_ops) WHERE memory_actor_id = 'public';
