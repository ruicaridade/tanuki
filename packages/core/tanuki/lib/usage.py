import asyncio
from dataclasses import replace
from decimal import Decimal

from opentelemetry import metrics
from opentelemetry.trace import StatusCode
from pydantic import ValidationError

from tanuki.errors.bot import StructuredOutputError
from tanuki.errors.control import ApprovalPendingError
from tanuki.lib.harness import HarnessTurn, sum_usage
from tanuki.lib.tracing import tracer
from tanuki.models.bot import Bot
from tanuki.schema.harness import HarnessResult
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


attempt_counter = meter.create_counter(
    name="tanuki.harness.attempts",
    unit="{attempt}",
    description="Harness runs observed by Tanuki, including retries",
)


def attributes_for(bot: Bot, model_id: str, plugin: str | None) -> dict[str, str]:
    return {
        "tanuki.bot.id": str(bot.id),
        "tanuki.bot.name": bot.name,
        "tanuki.plugin": plugin or "api",
        "gen_ai.request.model": model_id,
    }


def record_usage(attributes: dict[str, str], usage: TurnUsage) -> None:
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


def live_usage(turn: HarnessTurn, result: HarnessResult | None) -> TurnUsage:
    fresh = sum_usage(entries=turn.fresh)
    if result is None:
        return fresh

    total = result.usage
    restored = sum_usage(entries=turn.restored)
    cost = fresh.cost_usd if turn.fresh else None
    if total.cost_usd is not None and restored.cost_usd is not None:
        cost = max(total.cost_usd - restored.cost_usd, cost if cost is not None else Decimal(0))

    return TurnUsage(
        requests=max(fresh.requests, total.requests - restored.requests),
        input_tokens=max(fresh.input_tokens, total.input_tokens - restored.input_tokens),
        output_tokens=max(fresh.output_tokens, total.output_tokens - restored.output_tokens),
        cache_read_tokens=max(fresh.cache_read_tokens, total.cache_read_tokens - restored.cache_read_tokens),
        cache_write_tokens=max(
            fresh.cache_write_tokens, total.cache_write_tokens - restored.cache_write_tokens
        ),
        tool_calls=max(fresh.tool_calls, total.tool_calls - restored.tool_calls),
        cost_usd=cost,
    )


async def dispatch_turn(turn: HarnessTurn) -> HarnessResult:
    turn = replace(turn)
    attributes = attributes_for(
        bot=turn.context.bot, model_id=turn.model.model_id, plugin=turn.context.origin_plugin
    )
    attributes["tanuki.runtime"] = turn.model.runtime.name
    if turn.model.runtime.worker_harness is not None:
        attributes["tanuki.harness"] = turn.model.runtime.worker_harness
    result = None
    outcome = "failed"
    with tracer.start_as_current_span(
        name="tanuki.harness.run",
        attributes=attributes,
        record_exception=False,
        set_status_on_exception=False,
    ) as span:
        try:
            result = await turn.model.runtime.dispatch(turn=turn)
            turn.journal.check_replay()
            if turn.output_type is not None:
                try:
                    turn.output_type.model_validate_json(json_data=result.output)
                except ValidationError as error:
                    raise StructuredOutputError(usage=result.usage) from error

            outcome = "completed"
            return result
        except ApprovalPendingError:
            outcome = "waiting_for_approval"
            raise
        except asyncio.CancelledError:
            outcome = "cancelled"
            raise
        finally:
            if outcome == "failed":
                span.set_status(status=StatusCode.ERROR)
            span.set_attribute("tanuki.outcome", outcome)
            attempt_counter.add(amount=1, attributes={**attributes, "tanuki.outcome": outcome})
            usage = live_usage(turn=turn, result=result)
            if (
                usage.requests
                or usage.input_tokens
                or usage.output_tokens
                or usage.cache_read_tokens
                or usage.cache_write_tokens
                or (usage.cost_usd is not None and usage.cost_usd > 0)
            ):
                record_usage(attributes=attributes, usage=usage)
