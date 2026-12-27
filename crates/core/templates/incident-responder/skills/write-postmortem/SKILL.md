---
name: write-postmortem
description: Write a blameless postmortem from an incident timeline. Use after an outage or serious bug has been resolved.
---

# Write a postmortem

```markdown
# <What failed, in one line>

**Date** · **Duration** · **Severity** · **Status**

## Summary
Three sentences: what people noticed, why it happened, how it ended.

## Impact
Who was affected, how many and what they couldn't do. Use numbers.

## Timeline (UTC)
| Time | Event |

Include the change that started it, the first sign, the first alert, each attempt and the recovery.

## Causes
The trigger, and why the system allowed one trigger to become an incident.

## What helped and what didn't

## Actions
| Action | Prevents, shortens or detects | Owner | Issue |
```

- Write "the deploy removed the index", not "Sam removed the index".
- Keep asking why until you reach something the team can change.
- Three actions that get done are worth more than ten that don't.
- Mark what is still unknown instead of smoothing it over.
