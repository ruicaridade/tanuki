# GitHub

List `github` in `TANUKI_PLUGINS`. Install a GitHub App on the repositories the bot needs. Create a connection with the app ID, private key, owner and bot UUID. Each connection belongs to one bot. Assign the connection and grant individual tools in the bot's **Permissions** tab.

Set `TANUKI_GITHUB_MCP_URL` to a trusted [GitHub MCP server](https://github.com/github/github-mcp-server/blob/main/docs/remote-server.md) that accepts your app installation tokens. The default is `https://api.githubcopilot.com/mcp/`. Verify the server and organization support the selected authentication method before rollout. The API, GraphQL, web and MCP addresses must use HTTPS, except on the same machine. Core sends a read-only token for reads and uses a separate installation token for allowed writes. Workers receive neither token.

| Operation | Tool | Restrictions |
| --- | --- | --- |
| Comment | `github_add_issue_comment` | Issue or pull request body only. Automated delivery needs an explicit Allow grant. |
| Create branch | `github_create_branch` | The new branch must use the configured prefix. |
| Commit | `github_create_commit_on_branch` | Existing bot branch, expected head SHA and file contents or deletions. The default branch is excluded. |
| Open pull request | `github_create_pull_request` | Bot branch as head. Core forces drafts when configured. |
| Review | `github_pull_request_review_write` | Only `create` with the reviewed commit ID and an explicit review event. Approving is disabled by default. |

Set the owner on the connection. Use [bot settings](src/schema.rs) to restrict repositories, choose a branch prefix or change review permissions. Core checks the final arguments before requesting approval. Workflows post their comments through GitHub's REST API, so that delivery works without the MCP server. A review receipt links to the pull request because the MCP response does not include the review ID. Core records other links from the MCP server only when they point to `TANUKI_GITHUB_WEB_URL`.

A setup link from `GET /plugins/github/bots/{name}/app` works for one hour and finishes once. Starting another setup for the bot replaces it.

The commit adapter uses GitHub's [createCommitOnBranch mutation](https://docs.github.com/en/graphql/reference/mutations#createcommitonbranch). Pass the current revision as `expected_head_oid`, a message with a headline and the `file_changes` object. Additions include a repository-relative path and base64 contents. Deletions include a path. Core never reads the worker's checkout. Review the changes against the latest head if GitHub rejects a stale revision.
