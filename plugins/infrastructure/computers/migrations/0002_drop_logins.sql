DROP TABLE computers_logins;

ALTER TABLE computers
    DROP COLUMN has_agents,
    DROP COLUMN updated_at;
