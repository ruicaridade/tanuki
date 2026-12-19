from tanuki.errors.base import TanukiError


class DatadogRequestError(TanukiError):
    def __init__(self, action: str, reason: str) -> None:
        super().__init__(f"Datadog couldn't {action}: {reason}")
        self.action = action
        self.reason = reason
