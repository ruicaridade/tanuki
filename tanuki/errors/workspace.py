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
