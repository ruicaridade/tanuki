# Skill packages

Enable `skill_packages` to share skills from GitHub across bots. Administrators can install a package with `POST /plugins/skill_packages/packages`. Supply `repository` as `owner/repo`, an optional directory and a token if needed. Set `releases_only` to follow releases.

Tanuki checks for updates hourly and never installs one by itself. A newer revision shows as `available_revision` and `available_version` in `GET /plugins/skill_packages/packages` and on the package's dashboard card, and emits `skill_packages.update.found`. An administrator installs it from the card or with `POST /plugins/skill_packages/packages/{package_id}/refresh`, which takes the newest revision. Enabled skills become available to bots on subsequent turns.
