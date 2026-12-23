ALTER TABLE memory_messages ADD COLUMN IF NOT EXISTS said_by varchar(16);

UPDATE memory_messages SET said_by = 'BOT' WHERE role = 'RESPONSE' AND said_by IS NULL;

UPDATE memory_messages AS stored
SET text = left(coalesce((
    SELECT string_agg(part.said, E'\n' ORDER BY part.place, part.piece)
    FROM (
        SELECT listed.place, coalesce(pieces.piece, 0) AS piece, CASE
            WHEN listed.entry ->> 'type' = 'text' THEN listed.entry ->> 'text'
            WHEN listed.entry ->> 'type' IN ('image', 'audio', 'video', 'document')
                AND stored.role = 'REQUEST' THEN '[attachment]'
            WHEN listed.entry ->> 'part_kind' = 'text' THEN listed.entry ->> 'content'
            WHEN listed.entry ->> 'part_kind' = 'user-prompt' THEN CASE jsonb_typeof(pieces.said)
                WHEN 'string' THEN pieces.said #>> '{}'
                ELSE '[attachment]'
            END
        END AS said
        FROM jsonb_array_elements(coalesce(stored.message -> 'content', stored.message -> 'parts'))
            WITH ORDINALITY AS listed(entry, place)
        LEFT JOIN LATERAL jsonb_array_elements(CASE
            WHEN listed.entry ->> 'part_kind' <> 'user-prompt' THEN '[]'::jsonb
            WHEN jsonb_typeof(listed.entry -> 'content') = 'array' THEN listed.entry -> 'content'
            ELSE jsonb_build_array(listed.entry -> 'content')
        END) WITH ORDINALITY AS pieces(said, piece) ON true
    ) AS part
    WHERE part.said <> ''
), ''), 200000)
WHERE memory_actor_id = 'public'
    AND jsonb_typeof(message) = 'object'
    AND jsonb_typeof(coalesce(message -> 'content', message -> 'parts')) = 'array'
    AND (
        message @? '$.content[*] ? (@.type == "toolresult" || @.type == "toolcall")'
        OR message @? '$.parts[*] ? (@.part_kind like_regex "tool|retry")'
    );
