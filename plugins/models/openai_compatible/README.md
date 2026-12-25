# OpenAI-compatible services

Runs bots on any service with an OpenAI-compatible API, such as [OpenRouter](https://openrouter.ai), [Ollama](https://ollama.com), [vLLM](https://docs.vllm.ai), [LM Studio](https://lmstudio.ai) or OpenAI itself. It is a [model provider](../../README.md#adding-a-model-provider), so it runs in the [worker](../../../crates/worker/README.md) and Core never sees it or its key.

One worker serves one service. For a second one, run another worker with its own `TANUKI_WORKER_NAME` and pool.

## OpenRouter

```sh
export TANUKI_WORKER_PROVIDER=openai_compatible
export TANUKI_WORKER_NAME=openrouter
export TANUKI_WORKER_MODELS='["example/large-model", "example/small-model"]'
export TANUKI_OPENAI_COMPATIBLE_BASE_URL=https://openrouter.ai/api/v1
export TANUKI_OPENAI_COMPATIBLE_API_KEY="$OPENROUTER_API_KEY"
```

Name, context size and price of each model come from OpenRouter. Without `TANUKI_WORKER_MODELS` people choose from more than 300 models.

## Ollama

```sh
OLLAMA_CONTEXT_LENGTH=32768 ollama serve
ollama pull example-model
```

```sh
export TANUKI_WORKER_PROVIDER=openai_compatible
export TANUKI_WORKER_NAME=ollama
export TANUKI_OPENAI_COMPATIBLE_BASE_URL=http://localhost:11434/v1
export TANUKI_OPENAI_COMPATIBLE_CONTEXT_WINDOW=32768
```

Choose a model that can call tools, because bots answer with one. Set both context sizes to the same number. Ollama drops the start of a conversation that doesn't fit, without an error, so the worker has to know the size to summarize it in time.

## Settings

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_OPENAI_COMPATIBLE_BASE_URL` | required | The address in front of `/chat/completions`, usually ending in `/v1` |
| `TANUKI_OPENAI_COMPATIBLE_API_KEY` | none | The key, for services that need one |
| `TANUKI_OPENAI_COMPATIBLE_ALLOW_HTTP` | `false` | Allow plain HTTP to another machine, [without a key](#addresses-and-the-key) |
| `TANUKI_OPENAI_COMPATIBLE_API` | `chat` | `chat` for Chat Completions, or `responses` for the Responses API |
| `TANUKI_OPENAI_COMPATIBLE_CONTEXT_WINDOW` | `200000` | Tokens that fit in a model whose size the service doesn't say |
| `TANUKI_OPENAI_COMPATIBLE_READ_TIMEOUT` | `900` | Seconds to wait for the next part of an answer |

For OpenAI's newest models set `TANUKI_OPENAI_COMPATIBLE_API=responses`. They don't reason and call tools together on Chat Completions.

## Models

The worker reads the service's `/models` once, when it starts, so restart it after adding a model. It leaves out models that the service says can't call tools, write text or chat, and offers at most 500. From OpenAI it offers the ones in [Rig](https://github.com/0xPlaygrounds/rig)'s catalogue, because OpenAI also lists models for speech and images. `TANUKI_WORKER_MODELS` replaces the list, and can name a model that isn't on it. A service without a list needs it.

Context sizes are read from OpenRouter, vLLM and services that use the same fields. Prices are read from OpenRouter's fields, and for OpenAI from [genai-prices](https://github.com/pydantic/genai-prices). They are estimates: a higher price for long prompts or at busy hours isn't counted. A price that nobody states is shown as unknown, and a bot with a limit in dollars can't use such a model.

Fast and deep thinking become `medium` and `high` effort on OpenRouter and OpenAI, for models that reason. Other services keep their own setting. Reasoning that a service returns stays in the conversation.

## Addresses and the key

The key goes only to the address you set, over HTTPS or to the worker's own machine. The worker follows no redirects, never logs the key and refuses to start when the address would expose it.

Plain HTTP to another machine lets anyone on the way read and change conversations. `TANUKI_OPENAI_COMPATIBLE_ALLOW_HTTP=true` accepts that for a service on a network you trust, such as Ollama in the same cluster. A key is still refused there. The [chart](../../../charts/tanuki/README.md#a-model-server-in-the-cluster) shows the network rule such a worker needs.

## Failures

| The service says | What happens |
| --- | --- |
| Too many requests, overloaded or unreachable | Core tries the turn again after 10 seconds, a minute and five minutes |
| The conversation is too long | The worker summarizes it and asks once more |
| The key is wrong, the credit is used up, the model doesn't exist or can't read an image | The person is told so in the conversation |
