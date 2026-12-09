from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class PluginNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"no plugin named {name!r} receives events")
        self.name = name


class PluginRegistrationError(TanukiError):
    pass


class PluginEnvironmentConflictError(TanukiError):
    def __init__(self, name: str, plugins: tuple[str, str]) -> None:
        held, offered = plugins
        super().__init__(f"plugins {held!r} and {offered!r} both set the environment variable {name!r}")
        self.name = name
        self.plugins = plugins


class PayloadTooLargeError(HttpError):
    status_code = status.HTTP_413_CONTENT_TOO_LARGE

    def __init__(self, limit: int) -> None:
        super().__init__(detail=f"the request body is larger than {limit} bytes")
        self.limit = limit
