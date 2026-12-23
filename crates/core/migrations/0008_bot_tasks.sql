ALTER TABLE bot_controls ADD COLUMN task_limits jsonb;

CREATE TABLE bot_task_batches (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    request_id uuid NOT NULL,
    origin_event_id uuid NOT NULL,
    conversation_key varchar NOT NULL,
    participants jsonb NOT NULL,
    round integer NOT NULL,
    follow_up_id uuid,
    created_at timestamptz DEFAULT now() NOT NULL,
    finished_at timestamptz,
    CONSTRAINT pk_bot_task_batches PRIMARY KEY (id),
    CONSTRAINT fk_bot_task_batches_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX uq_bot_task_batches_open ON bot_task_batches (bot_id, conversation_key)
    WHERE finished_at IS NULL;
CREATE INDEX ix_bot_task_batches_origin_event_id ON bot_task_batches (origin_event_id);

CREATE TABLE bot_tasks (
    id uuid NOT NULL,
    batch_id uuid NOT NULL,
    position integer NOT NULL,
    text text NOT NULL,
    status varchar(16) NOT NULL,
    request_id uuid,
    result text,
    cost_usd numeric,
    CONSTRAINT pk_bot_tasks PRIMARY KEY (id),
    CONSTRAINT uq_bot_tasks_batch_id UNIQUE (batch_id, position),
    CONSTRAINT fk_bot_tasks_batch_id_bot_task_batches FOREIGN KEY (batch_id)
        REFERENCES bot_task_batches(id) ON DELETE CASCADE
);
