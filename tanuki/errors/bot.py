from fastapi import status

from tanuki.errors.base import HttpError, TanukiError
from tanuki.schema.turn import TurnUsage


class BotNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"no bot is named {name!r}")
        self.name = name


class BotExistsError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"a bot named {name!r} already exists")
        self.name = name


class BuiltinBotError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"bot {name!r} is built in and can't be changed or deleted")
        self.name = name


class BotModelError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, model_id: str) -> None:
        super().__init__(detail=f"{model_id!r} isn't one of the models bots can use; list the models first")
        self.model_id = model_id


class BotToolError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"{name!r} isn't one of the tools bots can use; list the tools first")
        self.name = name


class BotTurnError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"the bot couldn't finish its turn: {reason}")
        self.reason = reason


class StructuredOutputError(BotTurnError):
    def __init__(self, usage: TurnUsage) -> None:
        super().__init__(reason="The model did not return valid structured output.")
        self.usage = usage
