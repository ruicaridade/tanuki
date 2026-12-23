ALTER TABLE bot_request_charges DROP CONSTRAINT IF EXISTS fk_bot_request_charges_bot_id_bots;

CREATE INDEX ix_request_charges_time ON bot_request_charges (created_at);

ALTER TABLE bots ADD COLUMN created_by uuid;

ALTER TABLE bots ADD CONSTRAINT fk_bots_created_by_users
    FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL;

CREATE INDEX ix_bots_created_by ON bots (created_by);

UPDATE bots SET created_by = (
    SELECT user_id FROM bot_grants
    WHERE bot_id = bots.id AND granted_by = user_id AND level = 'OWNER'
    ORDER BY created_at LIMIT 1
) WHERE NOT builtin;
