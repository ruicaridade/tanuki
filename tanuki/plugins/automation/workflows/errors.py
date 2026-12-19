from fastapi import status

from tanuki.errors.base import HttpError


class InvalidWorkflowError(HttpError):
    detail = "Choose an action and a valid delivery option for this workflow."


class WorkflowDestinationError(HttpError):
    def __init__(self, *, position: int, bot: str | None = None) -> None:
        if bot is None:
            super().__init__(detail=f"Choose an available output for step {position}.")
        else:
            super().__init__(
                detail=f"Check the destination for step {position} and @{bot}'s connection and write access."
            )


class WorkflowsUnavailableError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "Workflows are unavailable."
