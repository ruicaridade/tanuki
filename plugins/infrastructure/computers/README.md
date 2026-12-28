# Computers

`computers` gives every bot its own computer: an isolated container or virtual machine with a disk that outlives it. A bot keeps its files and tools there, and all its conversations share them. Whoever may use a bot can reach what other people left on its computer, so make a private bot for private work.

Core doesn't run computers itself. It asks an [adapter](../../../crates/adapter/README.md), a separate program that knows the platform, and connects to each computer only through it. The [chart](../../../deploy/helm/tanuki/README.md#computers) sets one up. The plugin also needs `TANUKI_SECRET_KEY`, which seals each computer's token.

## Life of a computer

| Moment | What happens |
| --- | --- |
| A bot runs its first command | The computer starts |
| Another turn needs it | It is ready. Several turns can use it at the same time |
| Nobody has used it for `TANUKI_COMPUTERS_IDLE_SECONDS` | The computer is removed. The disk stays |
| A command runs in the background | The computer stays awake for up to `TANUKI_COMPUTERS_BACKGROUND_SECONDS` after its last use |
| Too many computers are awake | One that nobody uses goes to sleep. If all are busy, the turn waits and the person is told |
| Tanuki brings a new image | Computers move to it when no turn uses them |
| What runs the computers can't be reached | Bots still answer. One that needs its computer says why it can't use it, and a computer that kept running is used again later |
| The bot is deleted | The computer and the disk go too |

Programs don't survive sleep, and neither does `/tmp`. Files in the home folder do, and the [browser](#browser), if there is one, opens its last page again.

Tools in Core that take or write a file, such as `send_message` with an attachment, reach only the home folder and `/tmp`. A link that leads elsewhere is refused, and so is a link with an absolute target.

A bot's owner can restart or reset its computer on the bot's Computer tab. Both stop whatever runs there. A reset also deletes the disk. Admins see every computer, its isolation and its disk on the Computers page.

## Browser

Each computer runs one Chromium for its bot, started by the first tool that needs it. Its tabs, sign-ins and downloads belong to all of the bot's conversations. The profile is on the disk, so sign-ins survive a restart and sleep, until the site ends them or someone resets the computer.

Bots use it through the `browser_*` tools, which start denied like every plugin tool. An owner allows them under **Permissions**. They need a computer, so the bot also needs a file or shell tool. Playwright is installed as well, for scripts that a bot writes. Those run a Chromium of their own.

Chromium closes when nobody has used or watched it for `TANUKI_COMPUTERS_BROWSER_IDLE_SECONDS`, which frees its memory. It never closes during a step, while someone watches or has control, or while a download makes progress. The next tool starts it again, signed in as before, and opens the last page. Whatever was only on the page is gone, such as other tabs and a half-filled form, so a step that relies on it, such as a click, isn't done and the bot is told to read the page first.

`TANUKI_COMPUTERS_BROWSER=false` leaves the browser out. Bots then have none of these tools, owners see neither their permissions nor the live view, and computers run the image without Chromium and Playwright.

### Watching and taking control

A bot's owners can watch the browser on the Computer tab and take control, for example to sign in or solve a captcha. Watching wakes the computer.

- While someone has control, Core refuses the bot's browser tools, and so does the computer.
- Control ends when the owner hands it back or does nothing for five minutes. When they close the page or lose their connection, they have a minute to come back.
- The bot's next step afterwards isn't done. It gets the page as it is now instead, with a note that a person used it.
- Core checks that the viewer still owns the bot when they connect, every five seconds and each time they take control.
- Four people can watch a bot at once, each for an hour at a time. Pictures are sent only while someone watches, and a slow connection skips to the newest.

**Whoever can use a bot can make it act with the accounts signed in there.** Give a bot that is signed in somewhere only to people who may use that account.

### Asking for help

`ask_owner_for_help` posts the reason and a link in the conversation, and the turn waits for up to an hour, also across a restart of Core. It goes on when someone hands the browser back. If nobody comes, a notice says so and the bot goes on without it. In a dashboard chat, which has no notices, the link stands where the reply will be, and only the bot is told that nobody came.

### What the browser doesn't protect

- **The bot's own commands can read the profile**, including its cookies. They run as the same user on the same disk. Chromium is driven through a pipe, so there is no debugging port for them to connect to. On a kernel without Landlock, commands could also interfere with the running Chromium.
- Chromium's own sandbox is off, because a computer allows no user namespaces. The computer is the boundary, as it is for commands.
- What a person types goes to the computer and is never logged or stored by Core. The tools leave out what password fields contain, but a page that shows a secret shows it to the bot.
- The browser has the same network as the computer: no private address and no metadata service.

Chromium runs headless and says so. Some sites refuse it or ask for a captcha, and Tanuki does nothing to hide it. Uploading a file from your own device isn't possible while you have control.

## Settings

Each name starts with `TANUKI_COMPUTERS_`. The image, the limits of a computer and the kinds of isolation are [settings of the adapter](../../../crates/adapter/README.md).

| Variable | Default | Meaning |
| --- | --- | --- |
| `ADAPTER_URL` | required | The adapter's address, over HTTPS or on this machine |
| `ADAPTER_TOKEN` | required | The same token as in the adapter, at least 32 characters |
| `ADAPTER_CERTIFICATE` | public authorities | PEM. Trust only this certificate, for an adapter with one of its own |
| `ADAPTER_ALLOW_HTTP` | `false` | Allow plain HTTP to another address. Only for a private container network that nobody else is on |
| `BROWSER` | `true` | Whether computers have a browser |
| `BROWSER_IDLE_SECONDS` | `120` | How long an unused browser stays open |
| `AWAKE_LIMIT` | `4` | How many computers can be awake at once |
| `IDLE_SECONDS` | `900` | How long an unused computer stays awake |
| `BACKGROUND_SECONDS` | `21600` | How long background commands keep an unused computer awake |
| `START_SECONDS` | `240` | How long a computer may take to start before the turn fails |

## Isolation

Before each start the plugin asks the adapter what it has and takes the strongest: a virtual machine, a sandbox such as gVisor, or a plain container.

A bot's profile can ask for a sandbox or a virtual machine. If the adapter has none, the bot's turn is refused and the person is told why. The Computers page lists these bots, shows the level in use and warns when it is a plain container, which shares the kernel of its machine.

## What a computer can reach

- It runs as user 1000, without root, capabilities or credentials of the platform. Its root filesystem is read-only.
- It can open connections to DNS and to public addresses. Only the adapter can connect to it, on one port. Core speaks TLS through that connection, with a certificate and a token that are new at each start and that the adapter doesn't need.
- Before it runs anything, the program inside tries addresses that have to be closed, such as the platform's API, the cloud's metadata address, Core and the machine it runs on. The adapter lists them. It keeps trying until all are closed. If one still answers after `START_SECONDS`, the start fails with that reason.
- A bot whose profile says offline gets no network at all.

Everything on a computer is untrusted. Core only sends requests to it, limits the size of every answer, shows the browser's pictures only as images and gives it no address or token of Tanuki's own.

### The disk

Some storage, such as k3s's `local-path`, doesn't enforce the size of a volume. The program inside then measures the home folder itself. When it is nearly full, it stops background commands and starts no new ones. When it is over the limit, it stops every command that keeps writing, and new commands can't write a file larger than 16 MB. A fast writer can go past the limit for a few seconds first, so leave free space on the machine.

The person who last used a full computer is told. The bot can still run commands that delete files, and a reset empties the disk.

## Commands

Core talks to a small program on the computer, `tanuki-computer`, over TLS. This works the same on every platform, survives a restart of Core or the adapter without losing output, and gives long commands a log, a time limit and an end that anyone can ask for later.

`tanuki-computer` runs as the computer's first process and restarts its server if that crashes. Commands belong to a turn or to the background. When a turn ends, its commands are stopped and background ones stay. Output goes to files under `/tmp/tanuki/logs`, which a bot can read for six hours.

## Workflow code

A code step in a workflow runs on a new computer with no network and an empty disk, which is deleted afterwards. These don't count towards `AWAKE_LIMIT`.

## Another platform

[Write an adapter](../../../crates/adapter/README.md#write-one). Nothing in Core changes. The tests bring one that runs the program as a local process.
