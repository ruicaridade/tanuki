from tanuki.errors.base import HttpError, PermanentError, TanukiError, UnwrittenError


class GoogleDriveRequestError(TanukiError):
    def __init__(self, status_code: int | None, detail: str) -> None:
        super().__init__(detail if status_code is None else f"Google Drive answered {status_code}: {detail}")
        self.status_code = status_code


class GoogleDriveUnavailableError(GoogleDriveRequestError, UnwrittenError):
    pass


class GoogleDriveRefusedError(GoogleDriveRequestError, UnwrittenError, PermanentError):
    pass


class GoogleDriveCredentialError(UnwrittenError, PermanentError):
    def __init__(self) -> None:
        super().__init__(
            "the service account's private key can't sign requests; an admin needs to replace it"
        )


class GoogleDriveTokenError(UnwrittenError):
    def __init__(self, reason: str) -> None:
        super().__init__(
            f"Google wouldn't issue the service account a token ({reason}); an admin may need to grant "
            "its client id the connection's scope in domain-wide delegation"
        )
        self.reason = reason


class GoogleDriveFileUnavailableError(TanukiError):
    def __init__(self, file: str) -> None:
        super().__init__(f"this bot can't see a Google Drive file {file!r}; search Google Drive to find one")
        self.file = file


class GoogleDriveDriveNotAllowedError(TanukiError):
    def __init__(self, drive: str) -> None:
        super().__init__(f"this bot can't use shared drive {drive!r}; call list_google_shared_drives")
        self.drive = drive


class GoogleDriveNotFolderError(TanukiError):
    def __init__(self, name: str) -> None:
        super().__init__(f"{name!r} isn't a folder")
        self.name = name


class GoogleDriveFolderOutsideDriveError(TanukiError):
    def __init__(self, name: str, drive: str) -> None:
        super().__init__(f"folder {name!r} isn't in shared drive {drive!r}; search with only one of them")
        self.name = name
        self.drive = drive


class GoogleDriveFolderReadError(TanukiError):
    def __init__(self, name: str) -> None:
        super().__init__(f"{name!r} is a folder; search Google Drive with it as the folder to list it")
        self.name = name


class GoogleDriveUnreadableError(TanukiError):
    def __init__(self, name: str, mime_type: str) -> None:
        super().__init__(
            f"{name!r} is {mime_type}, which can't be read as text; Google Docs, Sheets, Slides "
            "and text files can"
        )
        self.name = name
        self.mime_type = mime_type


class GoogleDriveFileTooLargeError(TanukiError):
    def __init__(self, name: str, size: int, limit: int) -> None:
        super().__init__(f"{name!r} is {size} bytes, over the {limit}-byte limit for reading files")
        self.name = name
        self.size = size
        self.limit = limit


class GoogleDriveFormatError(TanukiError):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class GoogleDriveParseError(TanukiError):
    def __init__(self, name: str, reason: str) -> None:
        super().__init__(f"couldn't read {name!r}: {reason}")
        self.name = name
        self.reason = reason


class GoogleDriveConversionError(TanukiError):
    pass


class GoogleDriveNotificationError(HttpError):
    detail = "invalid Google Workspace notification"


class GoogleDriveWatchError(TanukiError):
    pass
