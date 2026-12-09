from fastapi import status

from tanuki.errors.base import HttpError


class ConversationNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, conversation_id: str) -> None:
        super().__init__(detail=f"no conversation {conversation_id!r} is in your memory")
        self.conversation_id = conversation_id
