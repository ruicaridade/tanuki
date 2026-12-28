CREATE TABLE IF NOT EXISTS skill_packages (
    id uuid NOT NULL,
    repository varchar(140) NOT NULL,
    directory varchar(255) NOT NULL,
    releases_only boolean NOT NULL,
    checked_revision varchar(64),
    credential text,
    name varchar(128),
    version varchar(128),
    revision varchar(64),
    request_id uuid,
    checked_at timestamptz,
    error text,
    skipped integer NOT NULL,
    CONSTRAINT pk_skill_packages PRIMARY KEY (id),
    CONSTRAINT uq_skill_packages_repository UNIQUE (repository, directory)
);

CREATE TABLE IF NOT EXISTS package_skills (
    id uuid NOT NULL,
    package_id uuid NOT NULL,
    name varchar(64) NOT NULL,
    description text NOT NULL,
    enabled boolean NOT NULL,
    CONSTRAINT pk_package_skills PRIMARY KEY (id),
    CONSTRAINT uq_package_skills_package_id UNIQUE (package_id, name),
    CONSTRAINT fk_package_skills_package_id_skill_packages FOREIGN KEY (package_id) REFERENCES skill_packages(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS ix_enabled_skill_name ON package_skills (name) WHERE enabled;

CREATE TABLE IF NOT EXISTS package_skill_files (
    skill_id uuid NOT NULL,
    path varchar(255) NOT NULL,
    content bytea NOT NULL,
    CONSTRAINT pk_package_skill_files PRIMARY KEY (skill_id, path),
    CONSTRAINT fk_package_skill_files_skill_id_package_skills FOREIGN KEY (skill_id) REFERENCES package_skills(id) ON DELETE CASCADE
);
