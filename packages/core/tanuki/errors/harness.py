from tanuki.errors.base import TanukiError


class HarnessRequestError(TanukiError):
    pass


class WorkerInterruptedError(TanukiError):
    pass
