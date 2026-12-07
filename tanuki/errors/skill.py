from tanuki.errors.base import TanukiError


class SkillPublishError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"couldn't publish the bundled skills: {reason}")
        self.reason = reason
