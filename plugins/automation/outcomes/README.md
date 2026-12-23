# Outcomes

Enable the optional `outcomes` plugin and run `tanuki migrate`. A bot can call three tools.

- `track_outcome` links a subject and expectation to the current turn. For example, track whether a particular pull request merges. The optional `evaluate_after` is a timestamp for review. Set up a separate schedule if a check should run automatically.
- `record_outcome` appends a result, observation and optional evidence to an expectation. Use `pending`, `unknown`, `succeeded` or `failed`. The source identifies the model turn.
- `search_outcomes` looks up a subject or ID and returns up to ten recent observations per expectation.

Reply reactions and integration receipts linked to the turn add observations with an unknown result. A message delivery receipt alone cannot establish that the underlying work succeeded. An integration must publish a receipt or a bot must inspect the external state to collect evidence.

Expectations belong to one bot. Searches include public records and the current conversation’s private records. Model writes require the original visibility scope. An independent scheduled conversation cannot append private evidence to another session. Raw memory stays unchanged. When a public conversation becomes private, its expectations and observations become private with it. Those recorded before `tanuki migrate` added this move only if the event that requested their turn is still in the event log.
