from fastapi import status

from tanuki.errors.base import HttpError


class DashboardMissingError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "Build the dashboard with make dashboard."


class AssetNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "Asset not found."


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


class ThreadNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This thread is unavailable."
