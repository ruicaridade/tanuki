from fastapi import status

from tanuki.errors.base import HttpError


class UnauthenticatedError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED
    detail = "this request carries no credentials Tanuki recognises"


class InvalidCredentialsError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"the credentials weren't accepted: {reason}")
        self.reason = reason


class AdminRequiredError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN
    detail = "only a Tanuki admin can do this"
