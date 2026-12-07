from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class HookDefinitionError(TanukiError):
    pass


class PluginNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"no plugin named {name!r} receives events")
        self.name = name


class PluginRegistrationError(TanukiError):
    pass
