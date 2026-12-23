ALTER TABLE skill_packages ADD COLUMN IF NOT EXISTS available_revision varchar(64);
ALTER TABLE skill_packages ADD COLUMN IF NOT EXISTS available_version varchar(128);
