from fastapi import status

from tanuki.errors.base import HttpError, PermanentError, TanukiError, UnwrittenError


class GithubApiError(TanukiError):
    def __init__(self, action: str, status_code: int, reason: str) -> None:
        super().__init__(f"GitHub refused to {action} ({status_code}): {reason}")
        self.action = action
        self.status_code = status_code
        self.reason = reason


class GithubUnavailableError(GithubApiError, UnwrittenError):
    pass


class GithubRefusedError(GithubApiError, UnwrittenError, PermanentError):
    pass


class GithubCredentialError(UnwrittenError, PermanentError):
    def __init__(self) -> None:
        super().__init__("the GitHub App's private key can't sign requests; an admin needs to replace it")


class GithubInstallationNotFoundError(UnwrittenError, PermanentError):
    def __init__(self, owner: str) -> None:
        super().__init__(f"the GitHub App isn't installed on {owner!r}; install it there first")
        self.owner = owner


class GithubSetupUnavailableError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "GitHub App setup needs TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY"


class GithubOwnerMissingError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST
    detail = "pass owner, or set TANUKI_GITHUB_OWNER, to name the organization or user for the app"


class GithubSetupError(HttpError):
    status_code = status.HTTP_400_BAD_REQUEST

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"GitHub App setup failed: {reason}")
        self.reason = reason


class GithubSetupConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, bot: str) -> None:
        super().__init__(
            detail=f"bot {bot!r} was connected to GitHub while this setup ran, so the new App wasn't "
            "kept; delete it on GitHub, settle which connection the bot keeps, and start again"
        )
        self.bot = bot


class GithubUpstreamError(HttpError):
    status_code = status.HTTP_502_BAD_GATEWAY
    detail = "GitHub couldn't finish creating the App; wait a moment and start the setup again"


class GithubUnreachableError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "Tanuki couldn't reach GitHub to create the App; wait a moment and start the setup again"
