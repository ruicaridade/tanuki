from decimal import Decimal
from typing import override
from uuid import uuid4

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

from tanuki.errors.control import ControlStoppedError
from tanuki.lib.checkpoints import OPERATION, TurnJournal
from tanuki.plugins.harnesses.pydantic_ai.schema import ToolOutcome
from tanuki.plugins.harnesses.pydantic_ai.usage import UsageMeter, response_cost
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
    def __init__(self, wrapped: Model, journal: TurnJournal, live_usage: UsageMeter) -> None:
        super().__init__(wrapped=wrapped)
        self.live_usage = live_usage
        self.journal = journal

    @override
    async def request(
        self,
        messages: list[ModelMessage],
        model_settings: ModelSettings | None,
        model_request_parameters: ModelRequestParameters,
    ) -> ModelResponse:
        step = None
        if OPERATION.get() is None:
            step = self.journal.next_step(name=f"model:{self.wrapped.model_name}")
            saved = self.journal.recorded.get(step)

            if saved is not None:
                return RESPONSE.validate_json(saved)

        charge = None
        if self.journal.control:
            price = self.live_usage.price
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

        self.live_usage.add(response=response)
        if charge is not None:
            await control.update_charge(
                db=self.journal.db,
                charge=charge,
                cost=response_cost(response=response, price=self.live_usage.price),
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
        if OPERATION.get() is not None:
            if self.journal.control:
                policy = await self.journal.control.check()
                if policy and call.tool_name in policy.approval_tools:
                    raise ControlStoppedError("A nested tool cannot obtain approval")
            with OPERATION.set(uuid4()):
                return await handler(args)

        step = self.journal.next_step(name=f"tool:{call.tool_name}:{call.tool_call_id}")
        saved = self.journal.recorded.get(step)

        if saved is not None:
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

        if self.journal.control:
            await self.journal.control.authorize(
                step=step, tool=call.tool_name, arguments=call.args_as_json_str()
            )
        local = call.tool_name in self.local
        operation_id = None if local else await self.journal.reserve(step=step)
        with OPERATION.set(operation_id):
            try:
                async with self.journal.db.begin_nested():
                    value = await handler(args)
            except ToolFailedError as error:
                await self._record(step=step, outcome=ToolOutcome(failed_part=error.tool_failed), local=local)
                raise
            except ToolRetryError as error:
                await self._record(step=step, outcome=ToolOutcome(feedback=error.tool_retry), local=local)
                raise
            except (ModelRetry, ToolFailed) as error:
                outcome = (
                    ToolOutcome(retry=str(error))
                    if isinstance(error, ModelRetry)
                    else ToolOutcome(failure=str(error))
                )
                await self._record(step=step, outcome=outcome, local=local)
                raise

            serialized = (
                value if isinstance(value, (BinaryContent, ToolReturn)) else to_jsonable_python(value)
            )
            await self._record(step=step, outcome=ToolOutcome(value=serialized), local=local)
            return value

    async def _record(self, step: str, outcome: ToolOutcome, local: bool) -> None:
        if local:
            await self.journal.save(step=step, result=outcome.model_dump_json())
        else:
            await self.journal.finish(step=step, result=outcome.model_dump_json())
