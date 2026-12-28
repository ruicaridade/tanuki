# A folder of your own

Everything you write for Tanuki lives in one folder outside this repository: skills, bot templates, connections to MCP servers, settings, plugins and model providers. An upgrade never changes it, and you can keep it in a Git repository of your own. This folder is a working example with one small thing of each kind.

| Path | Holds | Needs a [build](#plugins-and-model-providers) |
| --- | --- | --- |
| [`skills/<name>/`](skills) | A skill for every bot: a `SKILL.md` and the files it needs | No |
| [`templates/<name>/`](templates) | A [template for new bots](#bot-templates): a `BOT.md` and skills of its own | No |
| [`mcp.json`](mcp.json) | [Third-party MCP servers](../../plugins/README.md#third-party-mcp-integrations) and the tools you allow | No |
| [`tanuki.env`](tanuki.env) | Settings of Core and every plugin | No |
| [`workers/<name>.env`](workers) | Settings of one worker and its model provider | No |
| `secrets.env`, `workers/<name>.secrets.env` | The same, for secrets. [`.gitignore`](.gitignore) keeps them out of Git | No |
| [`plugins/<name>/`](plugins) with a `plugin.json` | A [plugin in any language](#plugins-in-any-language) | No |
| [`plugins/<name>/`](plugins) with a `Cargo.toml` | A Rust crate with a plugin or a model provider | Yes |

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

## Plugins in any language

A folder with a `plugin.json` and a program is a plugin. [`dice`](plugins/dice) is one in a single Python file, and the [plugin guide](../../plugins/README.md#a-plugin-as-its-own-program) lists what a plugin can do. After `tanuki apply`, turn it on under **Settings → General** in the dashboard. All plugins like this share one container, apart from Core and its database, and can read each other's files.

## Plugins and model providers

A crate is compiled into Tanuki on purpose: it runs with Core's rights, so build only code you trust. Each folder in `plugins` with a `Cargo.toml` is one crate. Copy an example and change it, its `name` first:

- [`notes`](plugins/notes) is a plugin with a table, two tools, a route and a tab on the bot's profile.
- [`parrot`](plugins/parrot) is a model provider that repeats what you say.

The [plugin guide](../../plugins/README.md) explains the rest. Three things matter for the build:

- **Dependencies.** Write `tanuki.workspace = true` in `Cargo.toml`, and the same for every crate that [Tanuki uses too](../../Cargo.toml). They then always fit the release you build for. Give others a version.
- **Queries.** `query!` is checked against your migrations in a database that exists only during the build. You need no database and no `.sqlx` folder.
- **Pages.** A page in `dashboard/extension.tsx`, written with the [dashboard SDK](../../plugins/interfaces/dashboard/web/sdk/README.md), is compiled into `dist`, which the plugin embeds. You need no Vite configuration. A plugin with npm packages of its own needs a `package-lock.json`.

### Build

With Docker, this builds for the release you run, and starts it:

```sh
~/.tanuki/tanuki/tanuki build
~/.tanuki/tanuki/tanuki apply
```

Turn a plugin on under **Settings → General** in the dashboard, or with `TANUKI_MORE_PLUGINS=notes` in `tanuki.env`. A model provider needs a worker that names it, as in [`workers/parrot.env`](workers/parrot.env).

Anywhere else, such as in CI or on a laptop, take the script from the release. It needs only Docker, `curl` and `tar`:

```sh
curl -fsSLO https://github.com/ruicaridade/tanuki/releases/latest/download/build
bash build --version <version> --name registry.example.com/me/tanuki --push ~/tanuki
```

The images are the released ones with your own `tanuki` and `tanuki-worker` programs inside, bundled plugins and dashboard included. The last two lines of the output name them. A name ends in a fingerprint of your plugins, so other plugins get another name.

The first build of a release takes about 35 minutes with two processors, or 7 with sixteen. After that, a change to a plugin takes less than two minutes, because Docker keeps what it compiled. It needs 4 GB of free memory and 10 GB of disk. `docker builder prune` frees it, together with the build cache of anything else you build. On a small server, build on another machine with `--push` and put the two names in `tanuki.env`. An image runs on the processor it was built on. For both x64 and ARM64, run the build on one machine of each, or pass `--platform linux/amd64,linux/arm64` and wait much longer.

Commit the two files that the build writes in `plugins`. `tanuki.lock` holds the release, the commit and checksum of its source and the checksums of its images, and a later build refuses anything else under the same version. `Cargo.lock` holds the version and checksum of every dependency.

We don't publish an image with everything compiled. It would add several gigabytes for each processor to every release, and save time only on the first build of each.

### Upgrade

Build for the new release while the old one runs, and then upgrade:

```sh
~/.tanuki/tanuki/tanuki build <version>
./install --version <version>
```

If a plugin doesn't fit the new release, the build fails and nothing changes. The installer refuses to upgrade past images that were built for another release, and says what to run.

To go back to the released images, remove the crates from `plugins`, turn them off in the dashboard or take their names out of `TANUKI_MORE_PLUGINS`, and run `tanuki build` and `tanuki apply`. The tables of a plugin stay.

## In a cluster

The installer takes the skills, the templates, the plugins with a `plugin.json` and `mcp.json` from a folder:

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

Your own images are values as well:

```yaml
image:
  repository: registry.example.com/me/tanuki
  tag: <version>-<fingerprint>
workerImage:
  repository: registry.example.com/me/tanuki-worker
  tag: <version>-<fingerprint>
plugins: [dashboard, chat, notes]
workers:
  - name: parrot
    provider: parrot
```

`plugins` and `workers` replace the whole list, so write down everything you use. To upgrade, build for the new release and give both its version and the new tags at once.
