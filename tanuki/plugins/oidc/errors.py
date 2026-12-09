from fastapi import status

from tanuki.errors.base import HttpError


class OidcProviderError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"the identity provider couldn't be reached: {reason}")
        self.reason = reason
