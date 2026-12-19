from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class HookDefinitionError(TanukiError):
    pass


class HookRegistrationError(TanukiError):
    pass


class MissingEventError(TanukiError):
    pass


class UncertainOperationError(TanukiError):
    pass


class ReplayConflictError(TanukiError):
    pass


class FailureNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This hook failure is no longer open"


class RetryUnavailableError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "This hook cannot be retried. Reconcile any external changes before resolving it."
