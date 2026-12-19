from opentelemetry import metrics

from tanuki.models.bot import Bot
from tanuki.schema.turn import TurnUsage

meter = metrics.get_meter("tanuki")
token_counter = meter.create_counter(
    name="tanuki.bot.tokens", unit="{token}", description="Tokens bots used, by token type"
)
cost_counter = meter.create_counter(
    name="tanuki.bot.cost", unit="USD", description="Estimated cost of bot model requests"
)
request_counter = meter.create_counter(
    name="tanuki.bot.requests", unit="{request}", description="Model requests bots made"
)


def record_usage(bot: Bot, model_id: str, plugin: str | None, usage: TurnUsage) -> None:
    attributes = {
        "tanuki.bot.id": str(bot.id),
        "tanuki.bot.name": bot.name,
        "tanuki.plugin": plugin or "api",
        "gen_ai.request.model": model_id,
    }
    tokens = {
        "input": usage.input_tokens,
        "cache_read": usage.cache_read_tokens,
        "cache_write": usage.cache_write_tokens,
        "output": usage.output_tokens,
    }

    request_counter.add(amount=usage.requests, attributes=attributes)

    for token_type, amount in tokens.items():
        token_counter.add(amount=amount, attributes={**attributes, "gen_ai.token.type": token_type})

    if usage.cost_usd is not None:
        cost_counter.add(amount=float(usage.cost_usd), attributes=attributes)
