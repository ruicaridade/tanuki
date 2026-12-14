---
name: google-drive-workflows
description: Use for Google Drive watch setup, changes to recurring workflows, or runs triggered by a Drive event or an agreed message.
---

## Choose the trigger

Process existing files only for a requested check or backfill. For ongoing work, resolve the target by ID. A folder watch covers direct children. Identify each additional folder the user wants covered.

For folder arrivals, cover both creation and moves into the folder. For discussions, establish whether replies count. Choose the matching events from `list_event_types`.

With polling, the first scan establishes a baseline. Watch a folder for arrivals and a file or folder for moves, renames or edits. A file that leaves before the next scan may go unseen. Comments, replies, approvals and permission changes require push delivery. If coverage is incomplete, explain the gap before offering another trigger.

## Set up future runs

Check for overlapping subscriptions. The oldest matching subscription wins per bot. Combine actions only where their scopes overlap, preserving each action's conditions.

For Drive events, use one equality condition on `folder_id` or `file_id`, with `in_conversation` off and `delivery` set to `none`. Specify the action or skill, any approval required and the authorized destination in the instruction. Confirm the bot can deliver there. Keep outputs outside the watched set when they could trigger another run.

Report coverage only for subscription IDs marked ACTIVE by `list_google_drive_watches`. Identify any gaps.

## On each run

Check the file's current location and state against the agreed scope. Check prior results for this file and change before repeating an action.
