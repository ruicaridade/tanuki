ALTER TABLE tool_approvals ADD COLUMN IF NOT EXISTS confirmers uuid[] NOT NULL DEFAULT '{}';
