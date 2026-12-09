from tanuki.errors.base import TanukiError


class RoleAssumptionError(TanukiError):
    def __init__(self, bot: str, role_arn: str, reason: str) -> None:
        super().__init__(f"bot {bot!r} couldn't assume {role_arn}, so it ran nothing this turn: {reason}")
        self.bot = bot
        self.role_arn = role_arn
        self.reason = reason
