# A folder of your own

Everything you write for Tanuki lives in one folder outside this repository: skills, bot templates, connections to MCP servers, settings and plugins. An upgrade never changes it, and you can keep it in a Git repository of your own. This folder is a working example with one small thing of each kind.

| Path | Holds |
| --- | --- |
| [`skills/<name>/`](skills) | A skill for every bot: a `SKILL.md` and the files it needs |
| [`templates/<name>/`](templates) | A [template for new bots](#bot-templates): a `BOT.md` and skills of its own |
| [`mcp.json`](mcp.json) | [Third-party MCP servers](../../plugins/README.md#third-party-mcp-integrations) and the tools you allow |
| [`tanuki.env`](tanuki.env) | Settings of Core and every plugin |
| [`workers/<name>.env`](workers) | Settings of one worker and its model provider |
| `secrets.env`, `workers/<name>.secrets.env` | The same, for secrets. [`.gitignore`](.gitignore) keeps them out of Git |
| [`plugins/<name>/`](plugins) | A [plugin in any language](#plugins) |

[Docker](../../deploy/compose/README.md) uses `~/tanuki`, or the folder you name with `--folder`. In a [cluster](#in-a-cluster), settings and workers are values of the chart, and the rest comes from this folder.

## Skills and MCP servers

Put a skill in `skills/<name>/SKILL.md`, with `name` and `description` at the top as in the [example](skills/release-notes/SKILL.md). `mcp.json` is a list of servers with their tools. It holds no credentials: an admin adds those in the dashboard as a connection, and assigns it to a bot.

With Docker, apply your changes:

```sh
~/.tanuki/tanuki/tanuki apply
```

Everything here takes effect when Tanuki restarts, never while it runs. `apply` first checks what you wrote. If something is wrong, it names the file and the reason, and leaves the running Tanuki alone. A skill that can't be used is never left out silently.

To check a folder without an installation:

```sh
docker run --rm --volume ~/tanuki:/etc/tanuki:ro --env TANUKI_FOLDER=/etc/tanuki \
  --env TANUKI_DATABASE_URL=postgres://none ghcr.io/ruicaridade/tanuki:<version> tanuki check
```

## Bot templates

A template is what a new bot starts from. Put it in `templates/<name>/BOT.md`: the profile at the top, as in the [example](templates/release-writer/BOT.md), and the soul below it. Skills that only this bot needs go in `templates/<name>/skills/<skill>/`. Creating a bot copies everything, so a change to the template reaches only new bots. To change one of [Tanuki's own](../../crates/core/templates), copy its folder and keep the name. [Bot templates](../../crates/core/README.md#bot-templates) lists every field.

## Plugins

A plugin is a folder with a `plugin.json` and a program, in any language and without a build. Copy an example and change it, its `name` first:

- [`dice`](plugins/dice) is a tool in a single Python file.
- [`notes`](plugins/notes) has a table, two tools, a route and a tab on the bot's profile.

The [plugin guide](../../plugins/README.md) lists what a plugin can do. After `tanuki apply`, turn it on under **Settings → General** in the dashboard, or with `TANUKI_MORE_PLUGINS=notes` in `tanuki.env`. All plugins share one container, apart from Core and its database, and trust each other: one can read another's files, or [listen](../../plugins/README.md#listening) in its place. So install only those you trust.

Model providers run in the worker and are [built into one of your own](../../plugins/README.md#adding-a-model-provider).

## In a cluster

The installer takes the skills, the templates, the plugins and `mcp.json` from a folder:

```sh
./install --context <name> --folder ~/tanuki
```

Give `--folder` again after a change. Without it, the cluster keeps what it has. The same as [values](../../deploy/helm/tanuki/values.yaml), for Helm or a GitOps pipeline:

```yaml
folder:
  mcpServers: []
  skills:
    release-notes:
      SKILL.md: |
        ---
        name: release-notes
        description: Write release notes.
        ---
        ...
  templates:
    release-writer:
      BOT.md: |
        ---
        display_name: Release Writer
        ...
  plugins:
    dice:
      plugin.json: |
        ...
      main.py: |
        ...
```

`helm upgrade --set-file 'folder.skills.release-notes.SKILL\.md=skills/release-notes/SKILL.md'` reads one file instead.

A ConfigMap carries them, which has room for 1 MB of text. For more, or for files that aren't text, put `skills`, `templates`, `plugins` and `mcp.json` in a volume and name it. Any kind of [volume](https://kubernetes.io/docs/concepts/storage/volumes/) works, such as a claim you filled yourself, or an image on clusters that can mount one. Restart Core after you change its content:

```yaml
folder:
  volume:
    persistentVolumeClaim:
      claimName: tanuki-folder
```

Core checks the folder before it starts. If something is wrong, `kubectl logs deployment/tanuki --container migrate` names the file and the reason.
