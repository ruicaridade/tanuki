CREATE INDEX ix_bot_task_batches_thread ON bot_task_batches (bot_id, conversation_key, team_id);
CREATE INDEX ix_bot_task_batches_team_id ON bot_task_batches (team_id, id) WHERE team_id IS NOT NULL;
