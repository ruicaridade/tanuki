from uuid import UUID

from tanuki.errors.base import HttpError, TanukiError


class ApprovalUnavailableError(HttpError):
    status_code = 409
    detail = "This approval is not pending"


class ApprovalPendingError(TanukiError):
    def __init__(self, approval_id: UUID) -> None:
        super().__init__(str(approval_id))
        self.approval_id = approval_id


class ControlStoppedError(TanukiError):
    pass


class PermissionUnavailableError(HttpError):
    status_code = 422
    detail = "This tool or permission is unavailable"
