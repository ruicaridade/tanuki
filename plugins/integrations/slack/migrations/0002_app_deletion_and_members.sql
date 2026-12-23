ALTER TABLE slack_workspaces ADD COLUMN removing boolean NOT NULL DEFAULT false;

ALTER TABLE slack_apps ALTER COLUMN status TYPE varchar(32);
ALTER TABLE slack_apps ADD COLUMN install_id uuid NOT NULL DEFAULT gen_random_uuid();

CREATE TABLE slack_members (
    team_id varchar(32) NOT NULL,
    user_id varchar(32) NOT NULL,
    confirmed boolean NOT NULL,
    recheck_at timestamptz NOT NULL,
    CONSTRAINT pk_slack_members PRIMARY KEY (team_id, user_id)
);
