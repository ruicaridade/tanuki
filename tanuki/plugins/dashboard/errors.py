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
    detail = "Check the bot installation, destination and channel access before activating."


class ThreadNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This thread is unavailable."
