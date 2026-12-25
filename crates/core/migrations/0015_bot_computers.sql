UPDATE bots
SET config = jsonb_set(
    config,
    '{isolation}',
    jsonb_strip_nulls(jsonb_build_object(
        'computer', CASE WHEN 'isolated' IN (config #>> '{isolation,harness}', config #>> '{isolation,workspace}')
                         THEN 'vm' ELSE 'any' END,
        'network', config #> '{isolation,network}',
        'timeout_seconds', config #> '{isolation,timeout_seconds}'
    ))
)
WHERE jsonb_typeof(config -> 'isolation') = 'object';

UPDATE bots
SET tools = (tools::jsonb - 'browser')::json
WHERE tools::jsonb ? 'browser';
