from fastapi import status

from tanuki.errors.base import HttpError


class UnauthenticatedError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED
    detail = "this request carries no credentials Tanuki recognises"


class AdminRequiredError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN

    def __init__(self, email: str) -> None:
        super().__init__(detail=f"{email} isn't a Tanuki admin, and only admins may do this")
        self.email = email


class InvalidCredentialsError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"the credentials weren't accepted: {reason}")
        self.reason = reason
