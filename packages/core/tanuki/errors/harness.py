from tanuki.errors.base import PermanentError, TanukiError


class HarnessRequestError(PermanentError):
    pass


class WorkerInterruptedError(TanukiError):
    pass
