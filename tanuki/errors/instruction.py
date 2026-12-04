from uuid import UUID

from fastapi import status

from tanuki.errors.base import HttpError


class InstructionNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, instruction_id: UUID) -> None:
        super().__init__(detail=f"no instruction has id {instruction_id}")
        self.instruction_id = instruction_id
