from tanuki.errors.base import TanukiError
from tanuki.schema.bot import BotStatus


class BotError(TanukiError):
    pass


class BotNotFoundError(BotError):
    def __init__(self, name: str) -> None:
        super().__init__(f"no bot is named {name!r}")
        self.name = name


class BotExistsError(BotError):
    def __init__(self, name: str) -> None:
        super().__init__(f"a bot named {name!r} already exists")
        self.name = name


class BuiltinBotError(BotError):
    def __init__(self, name: str) -> None:
        super().__init__(f"bot {name!r} is built in and can't be changed or deleted")
        self.name = name


class BotNotReadyError(BotError):
    def __init__(self, name: str, status: BotStatus) -> None:
        super().__init__(f"bot {name!r} is {status.value}, not ready")
        self.name = name
        self.status = status
