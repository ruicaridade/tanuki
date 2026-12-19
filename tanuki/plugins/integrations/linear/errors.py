from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class LinearAuthError(TanukiError):
    def __init__(self, connection: str, reason: str) -> None:
        super().__init__(f"Linear refused connection {connection!r}'s app credentials: {reason}")
        self.connection = connection
        self.reason = reason


class LinearSharedAppError(TanukiError):
    def __init__(self, connection: str) -> None:
        super().__init__(
            f"connection {connection!r} uses the same Linear OAuth app, and Linear revokes an app's tokens "
            "when another connection asks for different access; give each connection its own app"
        )
        self.connection = connection


class LinearApiError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"Linear rejected the request: {reason}")
        self.reason = reason


class LinearLookupError(TanukiError):
    def __init__(self, kind: str, value: str) -> None:
        super().__init__(f"Linear has no {kind} {value!r}")
        self.kind = kind
        self.value = value


class LinearAmbiguousLabelError(TanukiError):
    def __init__(self, name: str, choices: list[str]) -> None:
        super().__init__(f"Linear has several labels named {name!r}; pick one of {', '.join(choices)}")
        self.name = name
        self.choices = choices


class LinearTeamNotAllowedError(TanukiError):
    def __init__(self, team: str, allowed: list[str]) -> None:
        super().__init__(f"this bot may only write to Linear teams {', '.join(allowed)}, not {team}")
        self.team = team
        self.allowed = allowed


class LinearAvatarNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "no bot has that avatar"
