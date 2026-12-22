from fastapi import status

from tanuki.errors.base import HttpError


class WorkerCredentialError(HttpError):
    status_code = status.HTTP_401_UNAUTHORIZED
    detail = "the worker's credential is missing or no longer valid"


class WorkerRefusedError(HttpError):
    status_code = status.HTTP_403_FORBIDDEN
    detail = "the worker was revoked or doesn't match its pool"


class WorkerNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "no such worker has registered"


class WorkerConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "the worker's state doesn't allow this"


class TransferNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "Core isn't waiting for this file"


class MessageConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "the message is out of order or differs from the one already received"


class LeaseClosedError(HttpError):
    status_code = status.HTTP_410_GONE
    detail = "the turn ended before it answered this message"


class LeaseBusyError(HttpError):
    status_code = status.HTTP_429_TOO_MANY_REQUESTS
    detail = "too many messages are waiting for this turn"
