ALTER TABLE outcome_expectations ADD COLUMN conversation_key text;

UPDATE outcome_expectations AS expectation
SET conversation_key = request.payload ->> 'conversation_key'
FROM events AS request
WHERE request.id = expectation.request_id;

CREATE INDEX ix_outcome_public_conversation
    ON outcome_expectations (conversation_key text_pattern_ops) WHERE memory_actor_id = 'public';
