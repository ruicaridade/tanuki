from fastapi import status

from tanuki.errors.base import HttpError


class HarnessProvisionError(HttpError):
    status_code = status.HTTP_502_BAD_GATEWAY

    def __init__(self, reason: str) -> None:
        super().__init__(detail=reason)
        self.reason = reason


class HarnessInvokeError(HttpError):
    status_code = status.HTTP_502_BAD_GATEWAY

    def __init__(self, reason: str) -> None:
        super().__init__(detail=reason)
        self.reason = reason


class HarnessBusyError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, reason: str) -> None:
        super().__init__(detail=reason)
        self.reason = reason
