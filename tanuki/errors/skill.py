from pathlib import Path

from fastapi import status

from tanuki.errors.base import HttpError, TanukiError


class SkillFileConflictError(HttpError):
    status_code = status.HTTP_409_CONFLICT
    detail = "This file has changed or was removed. Copy your edits before reopening it."


class SkillNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"this bot has no skill named {name!r}")
        self.name = name


class SkillFileNotFoundError(HttpError):
    status_code = status.HTTP_404_NOT_FOUND

    def __init__(self, name: str, path: str) -> None:
        super().__init__(detail=f"skill {name!r} has no file {path!r}")
        self.name = name
        self.path = path


class SkillNameTakenError(HttpError):
    status_code = status.HTTP_409_CONFLICT

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"{name!r} is the name of a skill every bot has; pick another name")
        self.name = name


class SkillManifestError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"SKILL.md isn't valid: {reason}")
        self.reason = reason


class SkillPathError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, path: str) -> None:
        super().__init__(
            detail=f"{path!r} isn't a valid skill file path; use a relative path such as references/guide.md"
        )
        self.path = path


class SkillFileRequiredError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"skill {name!r} needs a SKILL.md before any other file")
        self.name = name


class SkillManifestDeleteError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, name: str) -> None:
        super().__init__(detail=f"SKILL.md can't be deleted on its own; delete skill {name!r} instead")
        self.name = name


class SkillTooLargeError(HttpError):
    status_code = status.HTTP_413_CONTENT_TOO_LARGE

    def __init__(self, reason: str) -> None:
        super().__init__(detail=reason)
        self.reason = reason


class SkillArchiveError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, reason: str) -> None:
        super().__init__(detail=f"the skill archive can't be used: {reason}")
        self.reason = reason


class SkillFileBinaryError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, name: str, path: str) -> None:
        super().__init__(
            detail=f"{path!r} in skill {name!r} isn't UTF-8 text; copy it to the workspace to work with it"
        )
        self.name = name
        self.path = path


class SkillWorkspaceError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self) -> None:
        super().__init__(detail="this bot has no workspace; give it file or shell tools first")


class SkillWorkspaceFileError(HttpError):
    status_code = status.HTTP_422_UNPROCESSABLE_CONTENT

    def __init__(self, path: str, reason: str) -> None:
        super().__init__(detail=f"{path!r} in the workspace can't be used: {reason}")
        self.path = path
        self.reason = reason


class SkillLibraryError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"the skill directories can't be used: {reason}")
        self.reason = reason


class DuplicateSkillError(TanukiError):
    def __init__(self, name: str, paths: tuple[Path, Path]) -> None:
        first, second = paths
        super().__init__(f"two skills are named {name!r}: {str(first)!r} and {str(second)!r}")
        self.name = name
        self.paths = paths
