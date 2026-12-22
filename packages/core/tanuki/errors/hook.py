from uuid import UUID

from fastapi import status

from tanuki.errors.base import HttpError, PermanentError, TanukiError


class HookDefinitionError(TanukiError):
    pass


class HookRegistrationError(PermanentError):
    pass


class MissingEventError(PermanentError):
    pass


class ReplyOriginError(TanukiError):
    def __init__(self, origin_event_id: UUID) -> None:
        super().__init__(f"the event {origin_event_id} that started this turn can't be replied to")
        self.origin_event_id = origin_event_id


class UncertainOperationError(PermanentError):
    pass


class ReplayConflictError(PermanentError):
    pass


class HookWaitingError(TanukiError):
    def __init__(self, topic: str) -> None:
        super().__init__(topic)
        self.topic = topic


class FailureNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This hook failure is no longer open"


class RetryUnavailableError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "This hook cannot be retried. Reconcile any external changes before resolving it."
