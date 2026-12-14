from collections.abc import Sequence

from alembic import op

revision: str = "e4cabebbf6f2"
down_revision: str | None = "e9578ad77628"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.execute("UPDATE bots SET model_id = 'bedrock:' || model_id WHERE model_id NOT LIKE 'bedrock:%'")
    op.execute(
        """
        UPDATE bots
        SET
            tools = (
                SELECT coalesce(json_agg(tool), '[]'::json)
                FROM json_array_elements_text(tools) AS tool
                WHERE tool <> 'code_interpreter'
            ),
            config = jsonb_set(
                config,
                '{builtin_tools}',
                (
                    SELECT jsonb_agg(DISTINCT granted)
                    FROM (
                        SELECT jsonb_array_elements_text(coalesce(config -> 'builtin_tools', '[]'::jsonb))
                        UNION
                        SELECT unnest(ARRAY['shell', 'read', 'write', 'edit'])
                    ) AS merged (granted)
                )
            )
        WHERE tools::jsonb @> '["code_interpreter"]'::jsonb
        """
    )


def downgrade() -> None:
    op.execute(
        """
        UPDATE bots
        SET tools = (tools::jsonb || '["code_interpreter"]'::jsonb)::json
        WHERE config -> 'builtin_tools' @> '["shell", "read", "write", "edit"]'::jsonb
        AND NOT tools::jsonb @> '["code_interpreter"]'::jsonb
        """
    )
    op.execute("UPDATE bots SET model_id = substr(model_id, 9) WHERE model_id LIKE 'bedrock:%'")
