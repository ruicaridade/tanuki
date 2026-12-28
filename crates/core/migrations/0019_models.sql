ALTER TABLE offered_models ADD COLUMN unlisted boolean NOT NULL DEFAULT false;

CREATE TABLE models (
    id text PRIMARY KEY,
    name text NOT NULL,
    description text NOT NULL DEFAULT '',
    runtime text NOT NULL,
    provider_model text NOT NULL,
    thinking jsonb,
    default_thinking jsonb,
    is_default boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX models_name_key ON models (lower(name));
CREATE UNIQUE INDEX models_default_key ON models (is_default) WHERE is_default;

ALTER TABLE bots ALTER COLUMN model_id DROP NOT NULL;

UPDATE bots SET model_id = NULL WHERE model_id !~ '^[^:]+:.+$';

WITH offered AS (
    SELECT DISTINCT ON (offers.runtime, choice.value ->> 'model_id')
        offers.runtime,
        choice.value ->> 'model_id' AS provider_model,
        choice.value ->> 'name' AS name,
        concat_ws(
            ' ', nullif(choice.value ->> 'summary', ''), nullif(choice.value ->> 'best_for', '')
        ) AS description,
        coalesce((choice.value ->> 'deprecated')::boolean, false) AS deprecated,
        choice.position
    FROM offered_models AS offers
    CROSS JOIN LATERAL jsonb_array_elements(offers.models) WITH ORDINALITY AS choice (value, position)
    ORDER BY offers.runtime, choice.value ->> 'model_id', offers.offered_at DESC
),
counted AS (
    SELECT *, count(*) OVER (PARTITION BY runtime) AS offers FROM offered
),
used AS (
    SELECT DISTINCT model_id FROM bots WHERE model_id IS NOT NULL
),
kept AS (
    SELECT runtime || ':' || provider_model AS id, runtime, provider_model, name, description, position
    FROM counted
    WHERE (offers <= 20 AND NOT deprecated)
        OR runtime || ':' || provider_model IN (SELECT model_id FROM used)
    UNION ALL
    SELECT model_id, split_part(model_id, ':', 1), substr(model_id, strpos(model_id, ':') + 1),
        substr(model_id, strpos(model_id, ':') + 1), '', 0
    FROM used
    WHERE model_id NOT IN (SELECT runtime || ':' || provider_model FROM offered)
),
named AS (
    SELECT *, count(*) OVER (PARTITION BY lower(name)) AS namesakes FROM kept
)
INSERT INTO models (id, name, description, runtime, provider_model, is_default)
SELECT id, CASE namesakes WHEN 1 THEN name ELSE name || ' (' || id || ')' END, description, runtime,
    provider_model,
    id = coalesce(
        (SELECT model_id FROM bots WHERE builtin AND model_id IS NOT NULL ORDER BY created_at LIMIT 1),
        (SELECT id FROM kept ORDER BY runtime, position LIMIT 1)
    )
FROM named;

UPDATE bots SET model_id = NULL WHERE builtin;

UPDATE bots
SET config = jsonb_set(
    config, '{thinking}', CASE config ->> 'thinking' WHEN 'deep' THEN '"high"' ELSE '"low"' END::jsonb
);

ALTER TABLE bots
ADD CONSTRAINT bots_model_id_fkey FOREIGN KEY (model_id) REFERENCES models (id);
