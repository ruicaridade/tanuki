CREATE TABLE IF NOT EXISTS slack_workspaces (
    id uuid NOT NULL,
    team_id varchar(32) NOT NULL,
    user_id varchar(32) NOT NULL,
    refresh_token_sealed text NOT NULL,
    access_token_sealed text NOT NULL,
    access_expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT pk_slack_workspaces PRIMARY KEY (id),
    CONSTRAINT uq_slack_workspaces_team_id UNIQUE (team_id)
);

CREATE TABLE IF NOT EXISTS slack_apps (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    status varchar(16) NOT NULL,
    failure_reason text,
    app_id varchar(32),
    client_id varchar(64),
    client_secret_sealed text,
    signing_secret_sealed text,
    manifest_digest varchar(64),
    bot_token_sealed text,
    bot_user_id varchar(32),
    installer_user_id varchar(32),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    icon_digest varchar(64),
    CONSTRAINT pk_slack_apps PRIMARY KEY (id),
    CONSTRAINT uq_slack_apps_app_id UNIQUE (app_id),
    CONSTRAINT uq_slack_apps_bot_id UNIQUE (bot_id, workspace_id),
    CONSTRAINT fk_slack_apps_workspace_id_slack_workspaces FOREIGN KEY (workspace_id) REFERENCES slack_workspaces(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS slack_turn_messages (
    id uuid NOT NULL,
    team_id varchar(32) NOT NULL,
    channel_id varchar(32) NOT NULL,
    ts varchar(32) NOT NULL,
    bot_id uuid NOT NULL,
    initiator_user_id uuid,
    created_at timestamptz NOT NULL,
    reply_to_request_id uuid,
    CONSTRAINT pk_slack_turn_messages PRIMARY KEY (id),
    CONSTRAINT uq_slack_turn_messages_team_id UNIQUE (team_id, channel_id, ts)
);
