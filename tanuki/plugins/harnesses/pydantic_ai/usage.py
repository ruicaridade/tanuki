from decimal import Decimal

from pydantic_ai import ModelResponse, ToolCallPart

from tanuki.lib.models import ModelPrice
from tanuki.schema.turn import TurnUsage

PER_MILLION = Decimal(1_000_000)


def response_usage(response: ModelResponse, price: ModelPrice | None) -> TurnUsage:
    usage = response.usage
    return TurnUsage(
        requests=1,
        input_tokens=usage.input_tokens,
        cache_read_tokens=usage.cache_read_tokens,
        cache_write_tokens=usage.cache_write_tokens,
        output_tokens=usage.output_tokens,
        cost_usd=response_cost(response=response, price=price),
        tool_calls=sum(isinstance(part, ToolCallPart) for part in response.parts),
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
