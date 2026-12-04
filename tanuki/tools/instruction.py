from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto.instruction import InstructionLogProtocol
from tanuki.schema.instruction import InstructionCreate, InstructionListItem
from tanuki.tools.base import Tool, ToolContext, describe


class InstructionTool(Tool):
    def __init__(self, db: AsyncSession, instructions: InstructionLogProtocol) -> None:
        self.db = db
        self.instructions = instructions

    @describe(
        "Save a lasting instruction when someone corrects how you behave or tells you how to act "
        "from now on. Don't use it for one-off requests about the current task.",
    )
    async def save_instruction(
        self, context: ToolContext, instruction: InstructionCreate
    ) -> InstructionListItem:
        saved = await self.instructions.save_instruction(
            bot=context.bot,
            session_id=context.session_id,
            instruction=instruction,
        )
        await self.db.commit()
        return InstructionListItem.model_validate(saved)
