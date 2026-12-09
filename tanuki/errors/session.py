from fastapi import status

from tanuki.errors.base import HttpError


class SessionConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, session_id: str) -> None:
        super().__init__(detail=f"session {session_id!r} belongs to another bot or person")
        self.session_id = session_id
