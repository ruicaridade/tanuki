from tanuki.errors.base import TanukiError


class AvatarRenderError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"the avatar couldn't be rendered: {reason}")
        self.reason = reason
