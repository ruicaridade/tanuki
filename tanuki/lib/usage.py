from dataclasses import dataclass
from decimal import Decimal
from typing import override

from opentelemetry import metrics
from pydantic_ai import ModelResponse, RunContext, ToolCallPart
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.models import ModelRequestContext

from tanuki.lib.models import ModelPrice
from tanuki.models.bot import Bot
from tanuki.schema.turn import TurnUsage

PER_MILLION = Decimal(1_000_000)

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


@dataclass
class UsageMeter(AbstractCapability[None]):
    price: ModelPrice | None
    requests: int = 0
    input_tokens: int = 0
    cache_read_tokens: int = 0
    cache_write_tokens: int = 0
    output_tokens: int = 0
    cost_usd: Decimal | None = Decimal(0)
    tool_calls: int = 0

    @override
    async def after_model_request(
        self,
        ctx: RunContext[None],
        *,
        request_context: ModelRequestContext,
        response: ModelResponse,
    ) -> ModelResponse:
        self.add(response=response)
        return response

    def add(self, response: ModelResponse) -> None:
        usage = response.usage
        cost = response_cost(response=response, price=self.price)

        self.requests += 1
        self.input_tokens += usage.input_tokens
        self.cache_read_tokens += usage.cache_read_tokens
        self.cache_write_tokens += usage.cache_write_tokens
        self.output_tokens += usage.output_tokens
        self.cost_usd = None if self.cost_usd is None or cost is None else self.cost_usd + cost
        self.tool_calls += sum(isinstance(part, ToolCallPart) for part in response.parts)

    def usage(self) -> TurnUsage:
        return TurnUsage(
            requests=self.requests,
            input_tokens=self.input_tokens,
            cache_read_tokens=self.cache_read_tokens,
            cache_write_tokens=self.cache_write_tokens,
            output_tokens=self.output_tokens,
            cost_usd=self.cost_usd,
            tool_calls=self.tool_calls,
        )


def response_cost(response: ModelResponse, price: ModelPrice | None) -> Decimal | None:
    usage = response.usage

    if price is not None:
        if price.long_context is not None and usage.input_tokens > price.long_context.above_input_tokens:
            price = price.long_context.price

        uncached = usage.input_tokens - usage.cache_read_tokens - usage.cache_write_tokens
        return (
            uncached * price.input
            + usage.cache_read_tokens * price.cache_read
            + usage.cache_write_tokens * price.cache_write
            + usage.output_tokens * price.output
        ) / PER_MILLION

    try:
        return response.cost().total_price
    except LookupError:
        return None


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
