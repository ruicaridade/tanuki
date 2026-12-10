from tanuki.errors.base import TanukiError


class CodeInterpreterProvisionError(TanukiError):
    def __init__(self, name: str, reason: str) -> None:
        super().__init__(f"code interpreter {name!r} couldn't be made ready: {reason}")
        self.name = name
        self.reason = reason
