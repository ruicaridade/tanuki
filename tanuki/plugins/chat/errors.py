from fastapi import status

from tanuki.errors.base import HttpError


class ThreadNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This thread is unavailable."


class ThreadWorkingError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "Wait for the bot to finish before settling this thread."
