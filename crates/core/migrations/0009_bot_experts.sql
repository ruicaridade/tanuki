CREATE TABLE bot_experts (
    bot_id uuid NOT NULL,
    expert_id uuid NOT NULL,
    CONSTRAINT pk_bot_experts PRIMARY KEY (bot_id, expert_id),
    CONSTRAINT ck_bot_experts_other CHECK (bot_id <> expert_id),
    CONSTRAINT fk_bot_experts_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE,
    CONSTRAINT fk_bot_experts_expert_id_bots FOREIGN KEY (expert_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE INDEX ix_bot_experts_expert_id ON bot_experts (expert_id);

ALTER TABLE bot_tasks ADD COLUMN expert_id uuid;

DROP INDEX uq_bot_task_batches_open;
CREATE INDEX ix_bot_task_batches_open ON bot_task_batches (bot_id, conversation_key)
    WHERE finished_at IS NULL;
CREATE INDEX ix_bot_task_batches_request_id ON bot_task_batches (request_id);
