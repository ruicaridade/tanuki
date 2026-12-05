from abc import abstractmethod
from datetime import datetime
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.instruction import Instruction
from tanuki.schema.instruction import DreamDetail, InstructionCreate, ScoredInstruction


class InstructionLogProtocol(Protocol):
    @abstractmethod
    async def save_instruction(
        self, bot: Bot, session_id: str, instruction: InstructionCreate
    ) -> Instruction: ...

    @abstractmethod
    async def list_instructions(self, bot: Bot) -> list[Instruction]: ...

    @abstractmethod
    async def get_instruction(self, bot: Bot, instruction_id: UUID) -> Instruction: ...

    @abstractmethod
    async def revoke_instruction(self, instruction: Instruction) -> Instruction: ...


class BotPromptProtocol(Protocol):
    @abstractmethod
    async def compose_prompt(self, bot: Bot, context: str | None = None) -> str: ...


class BotDreamProtocol(Protocol):
    @abstractmethod
    async def list_due_bots(self, before: datetime) -> list[Bot]: ...

    @abstractmethod
    async def dream(self, bot: Bot) -> None: ...


class DreamSynthesisProtocol(Protocol):
    @abstractmethod
    async def synthesize(
        self,
        bot: Bot,
        standing: str | None,
        instructions: list[ScoredInstruction],
    ) -> DreamDetail: ...
