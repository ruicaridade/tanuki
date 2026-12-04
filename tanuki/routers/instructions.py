from fastapi import APIRouter, Response, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import CurrentBot, CurrentInstruction, InstructionLogDep
from tanuki.schema.error import ErrorDetail
from tanuki.schema.instruction import InstructionListItem

router = APIRouter(prefix="/bots/{name}/instructions", tags=["instructions"])


@router.get("", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def list_instructions(bot: CurrentBot, instructions: InstructionLogDep) -> list[InstructionListItem]:
    return [
        InstructionListItem.model_validate(instruction)
        for instruction in await instructions.list_instructions(bot=bot)
    ]


@router.delete(
    "/{instruction_id}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}},
)
async def revoke_instruction(
    instruction: CurrentInstruction,
    instructions: InstructionLogDep,
    db: Database,
) -> Response:
    await instructions.revoke_instruction(instruction=instruction)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)
