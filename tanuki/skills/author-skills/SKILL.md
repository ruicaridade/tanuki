---
name: author-skills
description: Use when someone asks you to learn a reusable procedure, turn an example into a skill, or change an existing skill.
---

## Capture the decision

Identify what should trigger the skill, what the user supplies each time, and how they will judge the result. Use their example to separate reusable decisions from details that vary. Ask about a missing detail only if it changes what you would do.

Skills apply across this bot's conversations. Keep private examples, credentials and one-off destinations out of shared instructions. Use a blank template when the layout matters.

## Write for a future turn

If one of your own skills covers the request, read it and preserve unrelated behavior. Otherwise create a new skill.

Write the description in words a user would use to request the work. Put each decision beside the step it changes. State what to check, how to act on the result and when to stop for approval. Leave tool mechanics to the tool descriptions.

If the user defines an unusual row as one missing an owner, write “List rows with an empty Owner cell by row number. If every row has an owner, report that the check passed.”

For automatic runs, check for a supported trigger. If available, reference the skill by name in the subscription. Otherwise explain which step still needs a manual trigger.

## Verify the saved skill

Read back the saved instructions and check that each referenced file exists. Walk through one matching request and one nearby request that should skip the skill. Resolve ambiguous wording without performing the example's external actions.

Tell the user what will trigger the skill and identify any missing files, permissions or automation still needed.
