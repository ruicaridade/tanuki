CREATE TABLE message_files (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    name text NOT NULL,
    content bytea NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_message_files PRIMARY KEY (id),
    CONSTRAINT fk_message_files_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

ALTER TABLE message_files ALTER COLUMN content SET STORAGE EXTERNAL;

CREATE INDEX ix_message_files_bot_id ON message_files (bot_id);
CREATE INDEX ix_message_files_created_at ON message_files (created_at);
