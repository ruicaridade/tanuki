from tanuki.errors.base import TanukiError


class ToolNotFoundError(TanukiError):
    def __init__(self, bot: str, name: str) -> None:
        super().__init__(f"bot {bot!r} has no tool named {name!r}")
        self.bot = bot
        self.name = name


class ToolDefinitionError(TanukiError):
    pass
