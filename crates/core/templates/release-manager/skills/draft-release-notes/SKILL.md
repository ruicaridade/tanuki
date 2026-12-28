---
name: draft-release-notes
description: Write release notes from the changes since the last release. Use when preparing a release or a changelog.
---

# Draft release notes

1. Collect every merged change since the last release tag, with its author and link.
2. Leave out what users can't notice, such as refactoring, tests and build changes. Say at the end that they exist.
3. Group the rest under **New**, **Improved** and **Fixed**, and put **Breaking changes** first when there are any.
4. Write each entry as what someone can now do, or what no longer goes wrong. One sentence, present tense, no internal names.
5. For a breaking change, say who is affected and exactly what to do.
6. Reread the change behind each entry and correct what you overstated.

| Instead of | Write |
| --- | --- |
| Add pagination to the orders endpoint | The orders list loads in pages, so accounts with many orders open quickly. |
| Fix null check in exporter | Exporting a report without dates no longer fails. |

Match the format of earlier notes when the project has them.
