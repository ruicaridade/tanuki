CREATE TABLE IF NOT EXISTS users (
    id uuid NOT NULL,
    email varchar(320) NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_users PRIMARY KEY (id),
    CONSTRAINT uq_users_email UNIQUE (email)
);

CREATE TABLE IF NOT EXISTS identities (
    id uuid NOT NULL,
    plugin varchar(50) NOT NULL,
    external_id varchar(200) NOT NULL,
    user_id uuid NOT NULL,
    email varchar(320) NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_identities PRIMARY KEY (id),
    CONSTRAINT uq_identities_plugin UNIQUE (plugin, external_id),
    CONSTRAINT fk_identities_user_id_users FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS bots (
    id uuid NOT NULL,
    name varchar(32) NOT NULL,
    description text NOT NULL,
    soul text NOT NULL,
    model_id varchar(200) NOT NULL,
    tools json NOT NULL,
    builtin boolean NOT NULL,
    created_at timestamptz DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamptz DEFAULT CURRENT_TIMESTAMP NOT NULL,
    config jsonb DEFAULT '{}'::jsonb NOT NULL,
    display_name varchar(35) NOT NULL,
    avatar jsonb NOT NULL,
    CONSTRAINT pk_bots PRIMARY KEY (id),
    CONSTRAINT uq_bots_name UNIQUE (name)
);

CREATE TABLE IF NOT EXISTS bot_controls (
    bot_id uuid NOT NULL,
    paused boolean NOT NULL,
    hourly_usd numeric,
    daily_usd numeric,
    hourly_requests integer,
    daily_requests integer,
    approval_tools text[] NOT NULL,
    denied_tools text[] DEFAULT '{}'::text[] NOT NULL,
    tool_grants jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT pk_bot_controls PRIMARY KEY (bot_id),
    CONSTRAINT fk_bot_controls_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS bot_grants (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    user_id uuid NOT NULL,
    level varchar(16) NOT NULL,
    granted_by uuid,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_bot_grants PRIMARY KEY (id),
    CONSTRAINT uq_bot_grants_bot_id UNIQUE (bot_id, user_id),
    CONSTRAINT fk_bot_grants_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE,
    CONSTRAINT fk_bot_grants_granted_by_users FOREIGN KEY (granted_by) REFERENCES users(id) ON DELETE SET NULL,
    CONSTRAINT fk_bot_grants_user_id_users FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS bot_request_charges (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    cost_usd numeric,
    CONSTRAINT pk_bot_request_charges PRIMARY KEY (id),
    CONSTRAINT fk_bot_request_charges_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_request_charges_bot_time ON bot_request_charges (bot_id, created_at);

CREATE TABLE IF NOT EXISTS bot_sessions (
    id varchar(100) NOT NULL,
    bot_id uuid NOT NULL,
    memory_actor_id varchar(100) NOT NULL,
    context jsonb,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_bot_sessions PRIMARY KEY (id),
    CONSTRAINT fk_bot_sessions_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_bot_sessions_bot_id_memory_actor_id ON bot_sessions (bot_id, memory_actor_id);

CREATE TABLE IF NOT EXISTS bot_skills (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    name varchar(64) NOT NULL,
    description text NOT NULL,
    updated_by uuid,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_bot_skills PRIMARY KEY (id),
    CONSTRAINT uq_bot_skills_bot_id UNIQUE (bot_id, name),
    CONSTRAINT fk_bot_skills_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE,
    CONSTRAINT fk_bot_skills_updated_by_users FOREIGN KEY (updated_by) REFERENCES users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS bot_skill_files (
    id uuid NOT NULL,
    skill_id uuid NOT NULL,
    path varchar(255) NOT NULL,
    size integer NOT NULL,
    content bytea NOT NULL,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_bot_skill_files PRIMARY KEY (id),
    CONSTRAINT uq_bot_skill_files_skill_id UNIQUE (skill_id, path),
    CONSTRAINT fk_bot_skill_files_skill_id_bot_skills FOREIGN KEY (skill_id) REFERENCES bot_skills(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS connections (
    id uuid NOT NULL,
    plugin varchar(50) NOT NULL,
    name varchar(50) NOT NULL,
    credential text NOT NULL,
    settings jsonb NOT NULL,
    created_by uuid,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_connections PRIMARY KEY (id),
    CONSTRAINT uq_connections_plugin UNIQUE (plugin, name),
    CONSTRAINT fk_connections_created_by_users FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS bot_connections (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    connection_id uuid NOT NULL,
    plugin varchar(50) NOT NULL,
    settings jsonb NOT NULL,
    assigned_by uuid,
    created_at timestamptz DEFAULT now() NOT NULL,
    updated_at timestamptz DEFAULT now() NOT NULL,
    CONSTRAINT pk_bot_connections PRIMARY KEY (id),
    CONSTRAINT uq_bot_connections_bot_id UNIQUE (bot_id, plugin),
    CONSTRAINT fk_bot_connections_assigned_by_users FOREIGN KEY (assigned_by) REFERENCES users(id) ON DELETE SET NULL,
    CONSTRAINT fk_bot_connections_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE,
    CONSTRAINT fk_bot_connections_connection_id_connections FOREIGN KEY (connection_id) REFERENCES connections(id) ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS ix_bot_connections_connection_id ON bot_connections (connection_id);

CREATE TABLE IF NOT EXISTS subscriptions (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    event_type varchar(100) NOT NULL,
    filter jsonb NOT NULL,
    instruction text,
    delivery varchar(16) NOT NULL,
    created_by varchar(100) NOT NULL,
    expires_at timestamptz,
    created_at timestamptz NOT NULL,
    created_by_user_id uuid,
    origin varchar(16) DEFAULT 'USER' NOT NULL,
    home jsonb,
    CONSTRAINT pk_subscriptions PRIMARY KEY (id),
    CONSTRAINT fk_subscriptions_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE,
    CONSTRAINT fk_subscriptions_created_by_user_id_users FOREIGN KEY (created_by_user_id) REFERENCES users(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS ix_subscriptions_event_type ON subscriptions (event_type);

CREATE TABLE IF NOT EXISTS events (
    id uuid NOT NULL,
    type varchar(100) NOT NULL,
    key varchar(300) NOT NULL,
    payload jsonb NOT NULL,
    occurred_at timestamptz NOT NULL,
    causation_id uuid,
    correlation_id uuid NOT NULL,
    trace_parent varchar(64),
    hops integer NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT pk_events PRIMARY KEY (id),
    CONSTRAINT uq_events_key UNIQUE (key)
);

CREATE INDEX IF NOT EXISTS ix_events_causation_id ON events (causation_id);
CREATE INDEX IF NOT EXISTS ix_events_conversation ON events (type, ((payload ->> 'bot_id'::text)), ((payload ->> 'conversation_key'::text)), occurred_at, id);
CREATE INDEX IF NOT EXISTS ix_events_correlation_id ON events (correlation_id);
CREATE INDEX IF NOT EXISTS ix_events_occurred_at ON events (occurred_at);

CREATE TABLE IF NOT EXISTS event_keys (
    key varchar(300) NOT NULL,
    CONSTRAINT pk_event_keys PRIMARY KEY (key)
);

CREATE TABLE IF NOT EXISTS event_reactions (
    event_id uuid NOT NULL,
    hook varchar NOT NULL,
    correlation_id uuid NOT NULL,
    queue varchar NOT NULL,
    partition varchar,
    operation_id uuid,
    failure_id uuid,
    CONSTRAINT pk_event_reactions PRIMARY KEY (event_id, hook),
    CONSTRAINT uq_event_reactions_failure_id UNIQUE (failure_id),
    CONSTRAINT fk_event_reactions_event_id_events FOREIGN KEY (event_id) REFERENCES events(id)
);

CREATE INDEX IF NOT EXISTS ix_event_reactions_chain ON event_reactions (correlation_id);
CREATE INDEX IF NOT EXISTS ix_event_reactions_partition ON event_reactions (queue, partition);

CREATE TABLE IF NOT EXISTS turn_checkpoints (
    request_id uuid NOT NULL,
    step varchar NOT NULL,
    operation_id uuid,
    result varchar,
    CONSTRAINT pk_turn_checkpoints PRIMARY KEY (request_id, step),
    CONSTRAINT fk_turn_checkpoints_request_id_events FOREIGN KEY (request_id) REFERENCES events(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS tool_approvals (
    id uuid NOT NULL,
    bot_id uuid NOT NULL,
    request_id uuid NOT NULL,
    workflow_id varchar NOT NULL,
    step varchar NOT NULL,
    tool varchar NOT NULL,
    arguments varchar NOT NULL,
    expires_at timestamptz NOT NULL,
    approved boolean,
    reviewer_id uuid,
    CONSTRAINT pk_tool_approvals PRIMARY KEY (id),
    CONSTRAINT fk_tool_approvals_bot_id_bots FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS ix_approval_request_step ON tool_approvals (request_id, step);
CREATE INDEX IF NOT EXISTS ix_tool_approvals_bot_id ON tool_approvals (bot_id);
