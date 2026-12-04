from tanuki.errors.base import TanukiError


class DreamSynthesisError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason
