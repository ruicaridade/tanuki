from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class SecretKeyMissingError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "TANUKI_SECRET_KEY is not set"


class SecretUnreadableError(TanukiError):
    pass
