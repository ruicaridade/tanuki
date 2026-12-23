ALTER TABLE memory_messages ADD COLUMN IF NOT EXISTS conversation_key text;

UPDATE memory_messages AS message
SET conversation_key = known.conversation_key
FROM (
    SELECT DISTINCT ON (answered.session_id) answered.session_id, request.payload ->> 'conversation_key' AS conversation_key
    FROM memory_messages AS answered
    JOIN events AS request ON request.id = answered.reply_to_request_id
    WHERE request.payload ->> 'conversation_key' IS NOT NULL
    ORDER BY answered.session_id, answered."position"
) AS known
WHERE message.session_id = known.session_id AND message.conversation_key IS NULL;

CREATE INDEX IF NOT EXISTS ix_memory_messages_public_conversation
    ON memory_messages (conversation_key text_pattern_ops) WHERE memory_actor_id = 'public';
