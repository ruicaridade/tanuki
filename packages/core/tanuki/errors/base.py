from collections.abc import Mapping

from fastapi import status


class TanukiError(Exception):
    pass


class PermanentError(TanukiError):
    pass


class UnwrittenError(TanukiError):
    pass


class HttpError(TanukiError):
    status_code: int = status.HTTP_400_BAD_REQUEST
    detail: str = "the request couldn't be completed"
    headers: Mapping[str, str] | None = None

    def __init__(self, detail: str | None = None) -> None:
        if detail is not None:
            self.detail = detail

        super().__init__(self.detail)
