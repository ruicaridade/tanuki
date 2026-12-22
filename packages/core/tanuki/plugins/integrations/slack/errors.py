from uuid import UUID

from fastapi import status

from tanuki.errors.base import HttpError, PermanentError, TanukiError, UnwrittenError


class SlackNotConfiguredError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "Slack isn't configured: set TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY"


class SlackWorkspaceNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, team_id: str) -> None:
        super().__init__(detail=f"no Slack workspace {team_id!r} has been granted")
        self.team_id = team_id


class SlackGrantError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"Slack refused the configuration token: {reason}")
        self.reason = reason


class SlackInstallError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST

    def __init__(self, reason: str) -> None:
        super().__init__(detail=reason)
        self.reason = reason


class SlackEventError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST
    detail = "the request isn't a Slack event Tanuki understands"


class SlackSignatureError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED
    detail = "the request's Slack signature is missing or invalid"


class SlackAppMissingError(UnwrittenError, PermanentError):
    def __init__(self, team_id: str) -> None:
        super().__init__(f"the bot has no installed Slack app in workspace {team_id}")
        self.team_id = team_id


class SlackOriginMissingError(TanukiError):
    def __init__(self, origin_event_id: UUID) -> None:
        super().__init__(f"the Slack message {origin_event_id} that started this turn is gone")
        self.origin_event_id = origin_event_id


class SlackTargetError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class SlackApiCallError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class SlackUnavailableError(SlackApiCallError, UnwrittenError):
    pass


class SlackRefusedError(SlackApiCallError, UnwrittenError, PermanentError):
    pass


class SlackUploadUnconfirmedError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class SlackTeamRequiredError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, workspaces: int) -> None:
        super().__init__(
            detail=f"Tanuki has {workspaces} Slack workspaces; say which one by its team id"
            if workspaces
            else "no Slack workspace has been granted to Tanuki yet"
        )
        self.workspaces = workspaces


class SlackFileError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason
