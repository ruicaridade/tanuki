from uuid import UUID

from fastapi import status

from tanuki.errors.base import HttpError


class SessionConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, session_id: str) -> None:
        super().__init__(detail=f"session {session_id!r} belongs to another bot or person")
        self.session_id = session_id


class SessionHarnessConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "This session uses another harness. Start a new session to change harnesses."


class BotMessageNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, message_id: UUID) -> None:
        super().__init__(detail=f"no message {message_id} was sent to this bot by you")
        self.message_id = message_id
