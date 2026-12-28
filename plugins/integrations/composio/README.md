# Composio

Lets a bot use the apps a person connected in [Composio](https://composio.dev), such as Gmail or Notion. Composio keeps the catalogue of apps and tools, so a tool it adds works without changing or updating Tanuki.

Everything the bot reads or writes passes through Composio, which also holds the sign-ins to the apps. Prefer a native integration where Tanuki has one.

## Setting it up

1. Turn Composio on in the dashboard, or list `composio` in `TANUKI_PLUGINS`. It runs as [a program of its own](../../README.md#a-plugin-as-its-own-program).
2. Create a connection with a Composio Connect consumer key, which starts with `ck_`. The key reaches every app its account connected, so give each person's key its own connection. Project keys don't work.
3. Assign the connection to a bot and open the bot's **Apps** tab.
4. Turn on the Composio tools and add the apps the bot may use.

An admin can choose **Connect an account** on an app to sign in to it through Composio. Nobody else sees that link, and neither does the bot.

## What a bot may do

A bot has four tools: list its apps, search tools, read a tool's arguments, and run one tool. Being allowed to use `composio_run_tool` opens no app. For each call Tanuki asks Composio which app the tool belongs to and checks the owner's rules for that app and tool.

| Permission | Covers |
| --- | --- |
| `composio.<app>.read` | Tools that Composio marks as only reading |
| `composio.<app>.write` | Every other tool of the app |
| `composio.<app>.<TOOL>` | One tool, whatever the other two say |

- An app without rules is off.
- A tool counts as reading only when Composio marks it `readOnlyHint` and marks nothing that contradicts it. Tanuki never guesses from a tool's name.
- A tool without a mark, or with contradictory ones, waits for approval each time even when writes are allowed. An owner ends that by allowing the tool by name, on the Apps tab or with **Always allow this tool** on an approval. When Composio sends no marks, this applies to every tool.
- An approval shows the app, the account, the tool and its arguments, and covers only those.
- To hold a bot to some accounts, limit `account` to their IDs on `composio.<app>.read` and `composio.<app>.write` under **Permissions**. The limits also hold for tools allowed by name.
- Changing the connection ends every rule until an owner sets it again.

Tools that run code or manage Composio itself can't be searched, allowed or run. That covers its shell, workbench, raw request, feedback and skill tools.

## Limits

- A tool runs only for an app with a signed-in account. With several accounts, the bot has to name one.
- A run has 90 seconds. Results over 60,000 characters are cut, and the bot is told.
- When a run ends without a readable answer, the bot is told it may have happened. Tanuki never repeats it by itself.
- Composio's triggers aren't supported.

## Files

| File | Holds |
| --- | --- |
| [`plugin.json`](plugin.json) | What Tanuki knows without starting the program: the tools, the names of the rules for apps, the routes and the connection's form |
| [`catalog.rs`](src/catalog.rs), [`rules.rs`](src/rules.rs) | How a tool becomes a permission, what is blocked, and what a bot's owner decided |
| [`tools.rs`](src/tools.rs), [`schema.rs`](src/schema.rs) | The bot's tools, and what each one takes and returns |
| [`client.rs`](src/client.rs), [`answers.rs`](src/answers.rs) | The four requests Tanuki makes to Composio, and the parts of its answers that are used |
| [`routes.rs`](src/routes.rs) | What the Apps tab reads, and sign-in links |

The key goes only to Composio, over HTTPS, and redirects are always off, because one would carry the key to another host. `Composio::at(endpoint)?` takes another address for a program of your own; it must use HTTPS or loopback.
