from tanuki.errors.base import TanukiError


class ArchiveError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason
