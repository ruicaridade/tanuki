ALTER TABLE workflow_revisions ADD COLUMN conversation_keys text[] NOT NULL DEFAULT '{}';
