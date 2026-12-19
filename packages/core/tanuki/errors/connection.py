from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class ConnectionCheckError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT
    detail = "Could not verify access. Check the credentials, permissions and provider settings."


class IntegrationNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, plugin: str, known: list[str]) -> None:
        super().__init__(detail=f"no integration plugin is named {plugin!r}; use one of {known}")
        self.plugin = plugin


class ConnectionNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, plugin: str, name: str) -> None:
        super().__init__(detail=f"there's no {plugin} connection named {name!r}")
        self.plugin = plugin
        self.name = name


class ConnectionExistsError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, plugin: str, name: str) -> None:
        super().__init__(detail=f"a {plugin} connection named {name!r} already exists")
        self.plugin = plugin
        self.name = name


class ConnectionInUseError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, plugin: str, name: str, bots: list[str]) -> None:
        super().__init__(
            detail=f"the {plugin} connection {name!r} is still assigned to {bots}; disconnect them first"
        )
        self.plugin = plugin
        self.name = name
        self.bots = bots


class ConnectionInvalidError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, plugin: str, field: str, reason: str) -> None:
        super().__init__(detail=f"the {plugin} {field} isn't valid: {reason}")
        self.plugin = plugin
        self.field = field
        self.reason = reason


class BotConnectionExistsError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, bot: str, plugin: str) -> None:
        super().__init__(detail=f"{bot} is already connected to {plugin}; disconnect it first")
        self.bot = bot
        self.plugin = plugin


class BotConnectionNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, bot: str, plugin: str) -> None:
        super().__init__(detail=f"{bot} isn't connected to {plugin}")
        self.bot = bot
        self.plugin = plugin


class ConnectionChangedError(TanukiError):
    def __init__(self) -> None:
        super().__init__("The bot connection changed before delivery.")
