ALTER TABLE memory_messages ADD COLUMN team_id uuid, ADD COLUMN task_id uuid;

CREATE INDEX ix_memory_messages_team_id ON memory_messages (team_id) WHERE team_id IS NOT NULL;
CREATE INDEX ix_memory_messages_task_id ON memory_messages (task_id, id) WHERE task_id IS NOT NULL;
