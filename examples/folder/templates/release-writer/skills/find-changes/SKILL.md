---
name: find-changes
description: Find what changed since the last release. Use before writing release notes.
---

# Find changes

1. Find the last release tag with `git describe --tags --abbrev=0`.
2. List what was merged since then with `git log --merges --oneline <tag>..HEAD`.
3. Read each change that a customer could notice.
