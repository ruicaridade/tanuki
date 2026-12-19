# Amazon Bedrock

Install `tanuki[bedrock]` and register `BedrockPlugin(models=choices)` with a sequence of [BedrockChoice](choices.py) instances. The application chooses the model IDs, reasoning settings and optional prices. Configure AWS credentials and region for the worker.

Import the configured plugin from its model provider package.

```python
from tanuki.plugins.models.bedrock.choices import BedrockChoice
from tanuki.plugins.models.bedrock.plugin import BedrockPlugin
```

The Bedrock extra includes the [PydanticAI harness](../../harnesses/pydantic_ai/README.md). Tanuki registers the harness automatically when it builds the API.

Select a model on a bot with `bedrock:<model_id>`. The bot’s Fast or Deep setting selects the corresponding effort for that model. `TANUKI_BEDROCK_READ_TIMEOUT` defaults to 900 seconds.
