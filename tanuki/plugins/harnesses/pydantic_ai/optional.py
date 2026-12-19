import logging
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Self, override

from pydantic_ai import RunContext
from pydantic_ai.exceptions import AgentRunError, ApprovalRequired, CallDeferred, ModelRetry, ToolFailed
from pydantic_ai.messages import InstructionPart
from pydantic_ai.toolsets import AbstractToolset, ToolsetTool, WrapperToolset

CONTROL_FLOW = (ModelRetry, ToolFailed, CallDeferred, ApprovalRequired, AgentRunError)

logger = logging.getLogger(__name__)


@dataclass
class OptionalToolset(WrapperToolset[None]):
    source: str
    failed: bool = False
    entries: int = 0

    @override
    async def __aenter__(self) -> Self:
        try:
            await self.wrapped.__aenter__()
            self.entries += 1
        except Exception as error:
            self._lose(error=error)

        return self

    @override
    async def __aexit__(self, *arguments: object) -> bool | None:
        if self.entries == 0:
            return None

        self.entries -= 1

        try:
            return await self.wrapped.__aexit__(*arguments)
        except Exception as error:
            self._lose(error=error)
            return None

    @override
    async def for_run(self, ctx: RunContext[None]) -> AbstractToolset[None]:
        if self.failed:
            return self

        try:
            return await super().for_run(ctx=ctx)
        except Exception as error:
            self._lose(error=error)
            return self

    @override
    async def for_run_step(self, ctx: RunContext[None]) -> AbstractToolset[None]:
        if self.failed:
            return self

        try:
            return await super().for_run_step(ctx=ctx)
        except Exception as error:
            self._lose(error=error)
            return self

    @override
    async def get_tools(self, ctx: RunContext[None]) -> dict[str, ToolsetTool[None]]:
        if self.failed:
            return {}

        try:
            return await self.wrapped.get_tools(ctx=ctx)
        except Exception as error:
            self._lose(error=error)
            return {}

    @override
    async def call_tool(
        self, name: str, tool_args: dict[str, object], ctx: RunContext[None], tool: ToolsetTool[None]
    ) -> object:
        try:
            return await self.wrapped.call_tool(name=name, tool_args=tool_args, ctx=ctx, tool=tool)
        except CONTROL_FLOW:
            raise
        except Exception as error:
            self._report(message="toolset call failed", error=error)
            raise ToolFailed(f"{name} couldn't reach {self.source}: {_reason(error=error)}") from error

    @override
    async def get_instructions(
        self, ctx: RunContext[None]
    ) -> str | InstructionPart | Sequence[str | InstructionPart] | None:
        if not self.failed:
            try:
                return await super().get_instructions(ctx=ctx)
            except Exception as error:
                self._lose(error=error)

        return f"The {self.source} tools aren't answering this turn, so you can't use them; say so if asked."

    def _lose(self, error: Exception) -> None:
        self.failed = True
        self._report(message="toolset unavailable", error=error)

    def _report(self, message: str, error: Exception) -> None:
        logger.warning(message, extra={"source": self.source, "reason": _reason(error=error)})


def _reason(error: Exception) -> str:
    return str(error) or type(error).__name__
