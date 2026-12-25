# Amazon Bedrock

Runs bots on [Amazon Bedrock](https://aws.amazon.com/bedrock/) models. It is a [model provider](../../README.md#adding-a-model-provider), so it runs in the [worker](../../../crates/worker/README.md) and Core never sees it.

```sh
export TANUKI_WORKER_PROVIDER=bedrock
export TANUKI_WORKER_MODELS='["example.model-v1"]'
```

The default worker includes it. Name the models, because Bedrock doesn't list them itself. AWS credentials and the region come from the usual AWS variables, profile or role of the worker.

| Variable | Default | Meaning |
| --- | --- | --- |
| `TANUKI_BEDROCK_READ_TIMEOUT` | `900` | Seconds to wait for Bedrock |

## Choosing models in code

A worker with its own `main` can map thinking levels to a model's request fields, and set prices and descriptions.

```rust
let configuration = aws_configuration(Duration::from_secs(900)).await;
let price = Price {
    input: Decimal::from(3),
    cache_read: Decimal::new(3, 1),
    cache_write: Decimal::new(375, 2),
    output: Decimal::from(15),
};
let choice = BedrockChoice::new("example.model-v1", ReasoningStyle::ReasoningEffort).with_price(price);
let bedrock = Bedrock::new(&configuration).with_choices([choice]);

tanuki_worker::serve(settings, Arc::new(bedrock)).await
```

`BedrockChoice::new` takes a model ID or a `ModelChoice` with a name, a summary and what it's best for. `with_efforts` changes the effort for fast and deep thinking, `medium` and `xhigh` by default.

## Models that are too new

The context window, limits and price of a model come from the catalogues of [Rig](https://github.com/0xPlaygrounds/rig) and [genai-prices](https://github.com/pydantic/genai-prices). A new model is often missing from them. Name a similar one with `like`, and it lends its facts, and its price until the catalogue has one:

```rust
BedrockChoice::new("example.model-v2", ReasoningStyle::Reasoning).like("example.model-v1")
```

A price from `with_price` wins over both.

## Python conversations

Conversations and unfinished turns saved by the Python worker still open. `src/python_sessions.rs` converts them, and can be deleted once none are left. A Python worker can't continue a conversation this worker has saved.
