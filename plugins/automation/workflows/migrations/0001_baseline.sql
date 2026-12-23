CREATE TABLE IF NOT EXISTS workflow_definitions (
    subscription_id uuid NOT NULL,
    bot_id uuid NOT NULL,
    title varchar(90) NOT NULL,
    positions integer[] NOT NULL,
    destination varchar(300),
    graph jsonb,
    draft jsonb,
    CONSTRAINT pk_workflow_definitions PRIMARY KEY (subscription_id)
);

CREATE INDEX IF NOT EXISTS ix_workflow_definitions_bot_id ON workflow_definitions (bot_id);

CREATE TABLE IF NOT EXISTS workflow_recovery (
    workflow_id uuid NOT NULL,
    event_id uuid NOT NULL,
    CONSTRAINT pk_workflow_recovery PRIMARY KEY (workflow_id)
);

CREATE TABLE IF NOT EXISTS workflow_revisions (
    id uuid NOT NULL,
    workflow_id uuid NOT NULL,
    family_id uuid NOT NULL,
    bot_id uuid NOT NULL,
    user_id uuid NOT NULL,
    visibility varchar,
    requests varchar[] NOT NULL,
    plan varchar NOT NULL,
    delegated boolean NOT NULL,
    CONSTRAINT pk_workflow_revisions PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS ix_workflow_revisions_bot_id ON workflow_revisions (bot_id);
CREATE INDEX IF NOT EXISTS ix_workflow_revisions_family_id ON workflow_revisions (family_id);
CREATE INDEX IF NOT EXISTS ix_workflow_revisions_workflow_id ON workflow_revisions (workflow_id);

CREATE TABLE IF NOT EXISTS workflow_state (
    workflow_id uuid NOT NULL,
    bot_id uuid NOT NULL,
    name varchar(100) NOT NULL,
    value varchar NOT NULL,
    revision integer NOT NULL,
    CONSTRAINT pk_workflow_state PRIMARY KEY (workflow_id, bot_id, name)
);
