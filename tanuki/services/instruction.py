from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.instruction import InstructionNotFoundError
from tanuki.lib.clock import utc_now
from tanuki.models.bot import Bot
from tanuki.models.instruction import Instruction
from tanuki.proto.instruction import InstructionLogProtocol
from tanuki.queries import instruction as instructions
from tanuki.schema.instruction import InstructionCreate


class InstructionService(InstructionLogProtocol):
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    @override
    async def save_instruction(
        self, bot: Bot, session_id: str, instruction: InstructionCreate
    ) -> Instruction:
        return await instructions.create_instruction(
            db=self.db,
            bot=bot,
            summary=instruction.summary,
            urgency=instruction.urgency,
            session_id=session_id,
        )

    @override
    async def list_instructions(self, bot: Bot) -> list[Instruction]:
        return list(await instructions.list_instructions(db=self.db, bot=bot))

    @override
    async def get_instruction(self, bot: Bot, instruction_id: UUID) -> Instruction:
        if not await instructions.exists_instruction(db=self.db, bot=bot, instruction_id=instruction_id):
            raise InstructionNotFoundError(instruction_id=instruction_id)

        return await instructions.get_instruction(db=self.db, bot=bot, instruction_id=instruction_id)

    @override
    async def revoke_instruction(self, instruction: Instruction) -> Instruction:
        if instruction.revoked_at is not None:
            return instruction

        return await instructions.update_instruction_revoked(
            db=self.db,
            instruction=instruction,
            revoked_at=utc_now(),
        )
