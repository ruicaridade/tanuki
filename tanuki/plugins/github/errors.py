from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class GithubApiError(TanukiError):
    def __init__(self, action: str, status_code: int, reason: str) -> None:
        super().__init__(f"GitHub refused to {action} ({status_code}): {reason}")
        self.action = action
        self.status_code = status_code
        self.reason = reason


class GithubCredentialError(TanukiError):
    def __init__(self) -> None:
        super().__init__("the GitHub App's private key can't sign requests; an admin needs to replace it")


class GithubInstallationNotFoundError(TanukiError):
    def __init__(self, owner: str) -> None:
        super().__init__(f"the GitHub App isn't installed on {owner!r}; install it there first")
        self.owner = owner


class GithubRepositoryNotAllowedError(TanukiError):
    def __init__(self, repository: str, allowed: list[str]) -> None:
        super().__init__(f"you may not use {repository!r}; you may use {', '.join(allowed)}")
        self.repository = repository
        self.allowed = allowed


class GithubBranchNotAllowedError(TanukiError):
    def __init__(self, branch: str, reason: str) -> None:
        super().__init__(f"you may not push to {branch!r}: {reason}")
        self.branch = branch
        self.reason = reason


class GithubBranchMovedError(TanukiError):
    def __init__(self, branch: str, head: str, revision: str) -> None:
        super().__init__(
            f"branch {branch!r} now points at {head}, not the {revision} your copy is based on; "
            f"clone {branch!r} with github_prepare_clone, redo your changes on that copy, then commit"
        )
        self.branch = branch
        self.head = head
        self.revision = revision


class GithubWorkspaceError(TanukiError):
    pass


class GithubApprovalNotAllowedError(TanukiError):
    def __init__(self) -> None:
        super().__init__("you aren't allowed to approve pull requests; COMMENT or REQUEST_CHANGES instead")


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
