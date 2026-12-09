from fastapi import status

from tanuki.errors.base import HttpError


class BotRoleNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, bot: str) -> None:
        super().__init__(detail=f"bot {bot!r} has no AWS role")
        self.bot = bot


class RoleAssumptionError(HttpError):
    status_code = status.HTTP_502_BAD_GATEWAY

    def __init__(self, bot: str, role_arn: str, reason: str) -> None:
        super().__init__(
            detail=f"bot {bot!r} couldn't assume {role_arn}, so it ran nothing this turn: {reason}"
        )
        self.bot = bot
        self.role_arn = role_arn
        self.reason = reason
