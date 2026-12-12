from fastapi import status

from tanuki.errors.base import HttpError


class SigningKeysUnavailableError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "sign-in is temporarily unavailable"
