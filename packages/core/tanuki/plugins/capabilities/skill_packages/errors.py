from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class PackageNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND
    detail = "This skill package no longer exists."


class PackageConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "This repository and folder are already installed."


class PackageImportError(TanukiError):
    pass


class PackageUnavailableError(PackageImportError):
    pass
