from fastapi import status

from tanuki.errors.base import HttpError
from tanuki.schema.bot import BotStatus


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


class BotNotReadyError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, name: str, status: BotStatus) -> None:
        super().__init__(detail=f"bot {name!r} is {status.value}, not ready")
        self.name = name
        self.status = status


class BotModelError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, model_id: str) -> None:
        super().__init__(detail=f"{model_id!r} isn't one of the models bots can use; list the models first")
        self.model_id = model_id
