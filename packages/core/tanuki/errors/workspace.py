from tanuki.errors.base import TanukiError


class WorkspaceError(TanukiError):
    pass


class WorkspaceUnavailableError(WorkspaceError):
    pass


class WorkspaceTimeoutError(WorkspaceError):
    def __init__(self, message: str, *, stdout: str = "", stderr: str = "") -> None:
        super().__init__(message)
        self.stdout = stdout
        self.stderr = stderr


class WorkspaceFileError(WorkspaceError):
    def __init__(self, path: str, reason: str) -> None:
        super().__init__(f"{path!r} in the workspace can't be used: {reason}")
        self.path = path
        self.reason = reason


class WorkspaceMissingError(WorkspaceError):
    def __init__(self) -> None:
        super().__init__("this bot has no workspace; give it file or shell tools first")
