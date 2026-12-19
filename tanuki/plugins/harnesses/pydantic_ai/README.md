# PydanticAI

Install `tanuki[pydantic-ai]` to build a model provider for this harness. The [Bedrock extra](../../models/bedrock/README.md) already includes it. Register the provider with Tanuki and select its model as `<provider>:<model>`. The optional explicit plugin name is `pydantic_ai`. The harness itself offers no models.

## Migrating a custom provider

Subclass [PydanticAIModelPlugin](plugin.py) in place of the core `ModelPlugin`. Keep `models()` returning `ModelChoice` entries and `model(model_id, thinking)` returning a [BotModel](model.py) with the PydanticAI model and settings. Set prices on the model choices.

```python
from tanuki.lib.models import ModelChoice
from tanuki.plugins.harnesses.pydantic_ai.model import BotModel
from tanuki.plugins.harnesses.pydantic_ai.plugin import PydanticAIModelPlugin
```

The [agent builder](agent_builder.py) assembles capabilities, tools and MCP clients. The [checkpoint adapters](checkpoints.py) record model responses and tool effects through the core turn journal. The [steering adapter](steering.py) asks core for pending input between agent steps.

Existing sessions with a PydanticAI message array resume directly. After the next successful turn, core saves that history with the harness name. The [memory plugin](../../capabilities/memory/README.md) receives the new messages separately, so compaction of model history leaves its transcript intact.
