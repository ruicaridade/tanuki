from uuid import UUID

from tanuki.errors.base import TanukiError


class InstructionNotFoundError(TanukiError):
    def __init__(self, instruction_id: UUID) -> None:
        super().__init__(f"no instruction has id {instruction_id}")
        self.instruction_id = instruction_id
