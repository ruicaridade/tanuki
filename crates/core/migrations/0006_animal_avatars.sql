UPDATE bots
SET avatar = (avatar::jsonb - 'shape' - 'ears') || jsonb_build_object(
    'animal',
    COALESCE(
        avatar::jsonb ->> 'ears',
        CASE avatar::jsonb ->> 'shape'
            WHEN 'squircle' THEN 'tiger'
            WHEN 'pill' THEN 'bunny'
            WHEN 'bean' THEN 'otter'
            WHEN 'drop' THEN 'fox'
            WHEN 'ghost' THEN 'seal'
            WHEN 'onigiri' THEN 'penguin'
            WHEN 'cloud' THEN 'koala'
            WHEN 'star' THEN 'red_panda'
            ELSE 'tanuki'
        END
    )
)
WHERE avatar::jsonb ? 'shape';
