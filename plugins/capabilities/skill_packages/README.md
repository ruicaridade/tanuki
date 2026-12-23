# Skill packages

Enable `skill_packages` to share skills from GitHub across bots. Administrators can install a package with `POST /plugins/skill_packages/packages`. Supply `repository` as `owner/repo`, an optional directory and a token if needed. Set `releases_only` to follow releases.

Tanuki checks for updates hourly. Use `GET /plugins/skill_packages/packages` to inspect the library or `POST /plugins/skill_packages/packages/{package_id}/refresh` to request an update. Enabled skills become available to bots on subsequent turns.
