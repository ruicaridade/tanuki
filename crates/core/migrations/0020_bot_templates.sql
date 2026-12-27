ALTER TABLE bots ADD COLUMN open_to_everyone boolean NOT NULL DEFAULT false;
ALTER TABLE bot_controls ADD COLUMN suggested_tools jsonb NOT NULL DEFAULT '{}';

UPDATE bots SET
    open_to_everyone = true,
    soul = replace(soul, 'You can''t delete bots or change built-in bots.', 'You can''t delete bots.')
WHERE builtin;

INSERT INTO bot_controls (bot_id, paused, approval_tools)
SELECT id, false, '{}' FROM bots WHERE builtin
ON CONFLICT (bot_id) DO NOTHING;

UPDATE bot_controls SET tool_grants = tool_grants || (
    SELECT coalesce(jsonb_agg(jsonb_build_object('plugin', 'tanuki', 'tool', tool, 'decision', 'allow')), '[]')
    FROM unnest(ARRAY[
        'list_templates', 'read_template', 'list_bots', 'list_models', 'list_tools', 'create_bot',
        'update_bot', 'list_access', 'grant_access', 'revoke_access', 'list_connection_types',
        'list_connections', 'list_bot_connections', 'connect_bot', 'disconnect_bot', 'list_teams',
        'create_team', 'update_team', 'delete_team'
    ]) AS tool
    WHERE NOT EXISTS (
        SELECT 1 FROM jsonb_array_elements(tool_grants) AS held
        WHERE held ->> 'plugin' = 'tanuki' AND held ->> 'tool' = tool
    )
)
WHERE bot_id IN (SELECT id FROM bots WHERE builtin);

ALTER TABLE bots DROP COLUMN builtin;
