from decimal import Decimal
from typing import override

from pydantic import TypeAdapter
from pydantic_ai import ModelResponse, RunContext, ToolCallPart
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.capabilities.abstract import ValidatedToolArgs, WrapToolExecuteHandler
from pydantic_ai.exceptions import (
    ModelRequestRejectedError,
    ModelRetry,
    ToolFailed,
    ToolFailedError,
    ToolRetryError,
)
from pydantic_ai.messages import (
    BaseToolReturnPart,
    BinaryContent,
    FilePart,
    ModelMessage,
    ToolReturn,
    UserPromptPart,
    is_multi_modal_content,
)
from pydantic_ai.models import Model, ModelRequestParameters
from pydantic_ai.models.wrapper import WrapperModel
from pydantic_ai.settings import ModelSettings
from pydantic_ai.tools import ToolDefinition
from pydantic_ai_harness.compaction import estimate_token_count
from pydantic_core import to_jsonable_python

from tanuki.lib.checkpoints import OPERATION, TurnJournal
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.tool_executor import ToolExecutor
from tanuki.plugins.harnesses.pydantic_ai.schema import ToolOutcome
from tanuki.plugins.harnesses.pydantic_ai.usage import response_usage
from tanuki.queries import control

RESPONSE = TypeAdapter(ModelResponse)
ATTACHMENT_TOKENS = 4096


def estimated_input(messages: list[ModelMessage], parameters: ModelRequestParameters) -> int:
    attachments = 0
    for message in messages:
        for part in message.parts:
            if isinstance(part, UserPromptPart) and not isinstance(part.content, str):
                attachments += sum(is_multi_modal_content(value) for value in part.content)
            elif isinstance(part, BaseToolReturnPart):
                attachments += len(part.files)
            elif isinstance(part, FilePart):
                attachments += 1
    return (
        estimate_token_count(messages=messages)
        + attachments * ATTACHMENT_TOKENS
        + len(str(parameters).encode())
    )


class CheckpointModel(WrapperModel):
    def __init__(self, wrapped: Model, turn: HarnessTurn) -> None:
        super().__init__(wrapped=wrapped)
        self.turn = turn
        self.journal = turn.journal

    @override
    async def request(
        self,
        messages: list[ModelMessage],
        model_settings: ModelSettings | None,
        model_request_parameters: ModelRequestParameters,
    ) -> ModelResponse:
        price = self.turn.model.choice.price
        step = None
        if OPERATION.get() is None:
            step = self.journal.next_step(name=f"model:{self.wrapped.model_name}")
            saved = self.journal.recorded.get(step)

            if saved is not None:
                response = RESPONSE.validate_json(saved)
                self.turn.report_usage(step=step, usage=response_usage(response=response, price=price))
                return response

        charge = None
        if self.journal.control:
            estimate = Decimal("0.10")
            if price:
                size = estimated_input(messages=messages, parameters=model_request_parameters)
                output = (model_settings or {}).get("max_tokens") or 4096
                if price.long_context and size > price.long_context.above_input_tokens:
                    price = price.long_context.price
                estimate = (size * max(price.input, price.cache_write) + output * price.output) / 1_000_000
            charge = await self.journal.control.reserve(estimate=estimate)
        if step is not None:
            await self.journal.commit()

        try:
            response = await self.wrapped.request(
                messages=messages,
                model_settings=model_settings,
                model_request_parameters=model_request_parameters,
            )
        except ModelRequestRejectedError:
            if charge is not None:
                await control.update_charge(db=self.journal.db, charge=charge, cost=Decimal(0))
                if step is not None:
                    await self.journal.commit()
            raise

        usage = response_usage(response=response, price=self.turn.model.choice.price)
        self.turn.report_usage(step=step, usage=usage)
        if charge is not None:
            await control.update_charge(
                db=self.journal.db,
                charge=charge,
                cost=usage.cost_usd,
            )
        if step is not None:
            await self.journal.save(step=step, result=RESPONSE.dump_json(response).decode())
        return response


class CheckpointTools(AbstractCapability[None]):
    def __init__(self, journal: TurnJournal, local: frozenset[str]) -> None:
        self.journal = journal
        self.local = local

    @override
    async def wrap_tool_execute(
        self,
        ctx: RunContext[None],
        *,
        call: ToolCallPart,
        tool_def: ToolDefinition,
        args: ValidatedToolArgs,
        handler: WrapToolExecuteHandler,
    ) -> object:
        return await ToolExecutor(journal=self.journal).execute(
            name=call.tool_name,
            call_id=call.tool_call_id,
            arguments=call.args_as_json_str(),
            external_write=call.tool_name not in self.local,
            invoke=lambda: handler(args),
            encode=_encode,
            decode=_decode,
            failure=_failure,
        )


def _encode(value: object) -> str:
    serialized = value if isinstance(value, (BinaryContent, ToolReturn)) else to_jsonable_python(value)
    return ToolOutcome(value=serialized).model_dump_json()


def _decode(saved: str) -> object:
    outcome = ToolOutcome.model_validate_json(saved)
    if outcome.failed_part is not None:
        raise ToolFailedError(tool_failed=outcome.failed_part)
    if outcome.feedback is not None:
        raise ToolRetryError(tool_retry=outcome.feedback)
    if outcome.retry is not None:
        raise ModelRetry(outcome.retry)
    if outcome.failure is not None:
        raise ToolFailed(outcome.failure)
    return outcome.value


def _failure(error: Exception) -> str | None:
    if isinstance(error, ToolFailedError):
        return ToolOutcome(failed_part=error.tool_failed).model_dump_json()
    if isinstance(error, ToolRetryError):
        return ToolOutcome(feedback=error.tool_retry).model_dump_json()
    if isinstance(error, ModelRetry):
        return ToolOutcome(retry=str(error)).model_dump_json()
    if isinstance(error, ToolFailed):
        return ToolOutcome(failure=str(error)).model_dump_json()
    return None
