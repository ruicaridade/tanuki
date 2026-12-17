# GitHub

Install `tanuki[github]` and enable `github`. Install a GitHub App on the repositories the bot needs. Create a connection with the app ID, private key, owner and bot UUID. Each connection belongs to one bot.

The bot can read code, issues and pull requests, push to its own branches and open pull requests. By default, pull requests open as drafts and approvals are disabled. Use [bot settings](schema.py) to restrict repositories, choose a branch prefix or change review permissions.
