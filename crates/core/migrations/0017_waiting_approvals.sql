CREATE INDEX IF NOT EXISTS ix_tool_approvals_waiting ON tool_approvals (expires_at) WHERE approved IS NULL;
