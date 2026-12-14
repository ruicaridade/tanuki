---
name: edit-docx
description: Use when editing a Word DOCX, filling a Word template, tracking edits, anchoring comments in Word, or comparing DOCX versions.
---

## Locate the edit

For edits, work on a copy. Prefer edit_word_copy for exact text changes. If a count differs, inspect the affected paragraphs before trying again. For anchored comments or unsupported edits, check which editors or libraries the workspace provides. If only extracted text is available, return proposed edits with locations and say the file is unchanged. For comparisons, report which changes the extraction lets you verify.

Find each target in context. Word can split a single placeholder across several formatted runs. Match the combined text of a paragraph, then map the match back to its runs. Preserve surrounding text and formatting. Check tables, headers and footers when looking for repeated fields. Resolve ambiguous matches before editing.

## Choose how to represent the change

- For a filled template, replace only the matched spans. Check for leftover placeholders and repeated fields that disagree.
- For a comparison, align sections and table cells by their content. Compare both documents with pending revisions excluded to identify changes already made. Report pending revisions separately with their locations.
- For tracked edits, record the replacement as a deletion and insertion under your own identity. If the target overlaps an unresolved revision, leave that span unchanged and flag it for review.
- For an anchored comment, select the exact passage. Split runs at the boundaries if necessary. After saving, verify that the anchored range contains exactly the intended text.

When editing DOCX package XML directly, read [WordprocessingML](references/wordprocessingml.md).

## Check the result

For edited files, reopen the saved copy. Verify that rejecting only your revisions restores the input and accepting only yours produces the requested text. Check existing comments and revisions in both views. When layout matters, render and inspect the affected pages. Report any checks you could not perform.
