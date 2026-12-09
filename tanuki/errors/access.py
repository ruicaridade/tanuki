from collections.abc import Sequence

from fastapi import status

from tanuki.errors.base import HttpError
from tanuki.schema.access import BotAccessLevel

NOBODY = "no person could be identified behind this turn, so no access to bot {bot!r} can be checked"


class BotAccessDeniedError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN

    def __init__(
        self,
        bot: str,
        email: str | None,
        held: BotAccessLevel | None,
        needed: BotAccessLevel,
        owners: Sequence[str],
    ) -> None:
        super().__init__(detail=_describe(bot=bot, email=email, held=held, needed=needed, owners=owners))
        self.bot = bot
        self.email = email
        self.held = held
        self.needed = needed
        self.owners = list(owners)


class BotGrantNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, bot: str, email: str) -> None:
        super().__init__(detail=f"{email} has no access to bot {bot!r} to take away")
        self.bot = bot
        self.email = email


class BotGrantLastOwnerError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, bot: str, email: str) -> None:
        super().__init__(
            detail=(
                f"{email} is the last owner of bot {bot!r}; make someone else an owner first, "
                "or ask a Tanuki admin"
            ),
        )
        self.bot = bot
        self.email = email


def _describe(
    bot: str, email: str | None, held: BotAccessLevel | None, needed: BotAccessLevel, owners: Sequence[str]
) -> str:
    who = NOBODY.format(bot=bot) if email is None else f"{email} has {_holding(held=held)} to bot {bot!r}"
    return f"{who}, and {needed} is needed: {_ask(owners=owners)}"


def _holding(held: BotAccessLevel | None) -> str:
    return "no access" if held is None else f"{held} access"


def _ask(owners: Sequence[str]) -> str:
    if not owners:
        return "the bot has no owner yet, so ask a Tanuki admin for access"

    return f"ask one of its owners for access ({', '.join(owners)})"
