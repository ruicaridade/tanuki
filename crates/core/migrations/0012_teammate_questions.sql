ALTER TABLE bot_task_batches
    ADD COLUMN parent_task_id uuid,
    ADD CONSTRAINT fk_bot_task_batches_parent_task_id_bot_tasks FOREIGN KEY (parent_task_id)
        REFERENCES bot_tasks(id) ON DELETE CASCADE;
CREATE INDEX ix_bot_task_batches_parent_task_id ON bot_task_batches (parent_task_id);
