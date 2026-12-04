# Tanuki

Tanuki runs AI bots as independent services. The controller receives external events and relays messages between bots. Each bot owns its model, tools and private database.

## Setup

Install [uv](https://docs.astral.sh/uv/), then:

```sh
make setup
```

Export the API key for the provider named in `TANUKI_BOT_MODEL`, such as `ANTHROPIC_API_KEY`.

## Build

```sh
make build
make images
```

## Run

```sh
make migrate
make controller
make bot
```

The controller listens on <http://127.0.0.1:7434> and the bot on <http://127.0.0.1:7435>.

On Kubernetes:

```sh
helm install tanuki charts/tanuki --set 'bots[0].name=verifier' --set 'bots[0].model=anthropic:claude-sonnet-5-5'
```
