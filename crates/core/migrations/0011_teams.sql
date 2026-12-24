ALTER TABLE bots ADD COLUMN can_join_teams boolean DEFAULT true NOT NULL;
UPDATE bots SET can_join_teams = false WHERE builtin;

CREATE TABLE teams (
    id uuid NOT NULL,
    name varchar(50) NOT NULL,
    purpose varchar(500) NOT NULL,
    leader_id uuid NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_teams PRIMARY KEY (id)
);

CREATE UNIQUE INDEX uq_teams_name ON teams (lower(name));
CREATE INDEX ix_teams_leader_id ON teams (leader_id);

CREATE TABLE team_members (
    team_id uuid NOT NULL,
    bot_id uuid NOT NULL,
    role varchar(300) NOT NULL,
    CONSTRAINT pk_team_members PRIMARY KEY (team_id, bot_id),
    CONSTRAINT fk_team_members_team_id_teams FOREIGN KEY (team_id) REFERENCES teams(id) ON DELETE CASCADE,
    CONSTRAINT fk_team_members_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE INDEX ix_team_members_bot_id ON team_members (bot_id);

ALTER TABLE teams ADD CONSTRAINT fk_teams_leader_id_team_members FOREIGN KEY (id, leader_id)
    REFERENCES team_members(team_id, bot_id) DEFERRABLE INITIALLY DEFERRED;

ALTER TABLE bot_task_batches ADD COLUMN team_id uuid;
ALTER TABLE bot_tasks RENAME COLUMN expert_id TO assignee_id;
DROP TABLE bot_experts;

UPDATE bot_controls SET
    denied_tools = array_replace(denied_tools, 'start_tasks', 'delegate_tasks'),
    approval_tools = array_replace(approval_tools, 'start_tasks', 'delegate_tasks'),
    tool_grants = (
        SELECT coalesce(jsonb_agg(
            CASE WHEN held.value @> '{"plugin": "tanuki", "tool": "start_tasks"}'
                THEN held.value || '{"tool": "delegate_tasks"}'
                ELSE held.value
            END ORDER BY held.position
        ), '[]')
        FROM jsonb_array_elements(tool_grants) WITH ORDINALITY AS held (value, position)
    );
UPDATE tool_approvals SET tool = 'delegate_tasks' WHERE tool = 'start_tasks';
