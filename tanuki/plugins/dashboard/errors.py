from fastapi import status

from tanuki.errors.base import HttpError


class DashboardMissingError(HttpError):
    status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    detail = "Build the dashboard with make dashboard."


class AssetNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "Asset not found."
