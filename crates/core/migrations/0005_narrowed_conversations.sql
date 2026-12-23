CREATE TABLE narrowed_conversations (
    prefix text NOT NULL,
    memory_actor_id varchar(100) NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_narrowed_conversations PRIMARY KEY (prefix)
);
