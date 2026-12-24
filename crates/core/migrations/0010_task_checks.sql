ALTER TABLE bot_tasks
    ADD COLUMN checks uuid,
    ADD COLUMN unchecked_reason text,
    ADD CONSTRAINT uq_bot_tasks_checks UNIQUE (checks),
    ADD CONSTRAINT fk_bot_tasks_checks_bot_tasks FOREIGN KEY (checks) REFERENCES bot_tasks(id) ON DELETE CASCADE;
