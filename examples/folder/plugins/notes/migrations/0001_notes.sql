CREATE TABLE notes (
    id uuid PRIMARY KEY,
    bot_id uuid NOT NULL,
    text text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX notes_bot_id_created_at ON notes (bot_id, created_at DESC);
