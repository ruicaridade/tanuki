ALTER TABLE computers ADD COLUMN isolation jsonb;

UPDATE computers
SET isolation = CASE level
    WHEN 'GVISOR' THEN '{"level": "sandbox", "name": "gVisor"}'::jsonb
    WHEN 'KATA' THEN '{"level": "vm", "name": "Kata"}'::jsonb
    WHEN 'NITRO' THEN '{"level": "vm", "name": "Nitro"}'::jsonb
    ELSE '{"level": "container", "name": "Container"}'::jsonb
END
WHERE level IS NOT NULL;

ALTER TABLE computers DROP COLUMN level, DROP COLUMN address;
ALTER TABLE computers RENAME COLUMN image TO revision;
