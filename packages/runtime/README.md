# Tanuki runtime

Workers connect outbound to the [remote harness](../../tanuki/plugins/harnesses/remote/README.md) in core. Run the commands below from the repository root.

## Standalone PydanticAI

Core and the worker are independent applications. The root distribution keeps its existing name and import paths. Both applications depend on `tanuki-protocol`. Install the matching protocol wheel alongside each application when using release artifacts.

```python
from os import environ

from tanuki import Tanuki
from tanuki.plugins.harnesses.remote.plugin import RemoteHarness
from tanuki.plugins.harnesses.remote.schema import RuntimePool

app = Tanuki()
app.register(
    plugin=RemoteHarness(
        pool=RuntimePool(
            token=environ["TANUKI_WORKER_TOKEN"],
            models=(environ["BEDROCK_MODEL_ID"],),
        )
    )
)
api = app.api()
```

Set `TANUKI_WORKER_URL` to the core origin, `TANUKI_WORKER_TOKEN` to the matching secret and `TANUKI_WORKER_MODELS` to a JSON array of model IDs. Give only the worker the AWS credentials and region needed for inference. Run `uv run --package tanuki-runtime --extra pydantic-ai --extra bedrock python -m tanuki_runtime`. Select `remote:<model-id>` for a new conversation. A consuming application can instead pass a model factory to `PydanticHarness` to customize model settings by ID and thinking level. Existing in-process harnesses remain available during migration. Start a new conversation when switching harnesses.
