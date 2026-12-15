from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from cryptography.hazmat.primitives.serialization import load_pem_private_key
from pydantic import AfterValidator, Field, SecretStr, StringConstraints

from tanuki.schema.base import Schema

PLUGIN_NAME = "google_drive"
EMAIL_PATTERN = r"^[^@\s]{1,64}@[^@\s]{1,255}$"
COMMENT_CURSOR = r"^(embedded:[0-9]{1,9}|drive:[^\s]{1,2000})$"

GoogleDriveId = Annotated[
    str,
    StringConstraints(pattern=r"^[A-Za-z0-9_-]{1,200}$"),
    Field(description="A Google Drive file, folder or shared drive id, as in its URL"),
]
GoogleEmail = Annotated[str, StringConstraints(pattern=EMAIL_PATTERN)]


def _signing_key(key: SecretStr) -> SecretStr:
    try:
        load_pem_private_key(data=key.get_secret_value().encode(), password=None)
    except (ValueError, TypeError) as error:
        raise ValueError("must be the service account's PEM private key") from error

    return key


class GoogleDriveCredential(Schema):
    client_email: Annotated[
        GoogleEmail,
        Field(
            title="Service account email",
            description="The service account's email, client_email in its JSON key",
        ),
    ]
    private_key_id: Annotated[
        str,
        StringConstraints(pattern=r"^[A-Za-z0-9]{1,100}$"),
        Field(description="private_key_id in the JSON key"),
    ]
    private_key: Annotated[
        SecretStr,
        AfterValidator(_signing_key),
        Field(description="private_key in the JSON key, the PEM block with its line breaks"),
    ]


class GoogleDriveNotifications(Schema):
    topic: Annotated[
        str, StringConstraints(pattern=r"^projects/[a-z0-9-]+/topics/[A-Za-z][A-Za-z0-9_.~%+-]+$")
    ]
    subscription: Annotated[
        str, StringConstraints(pattern=r"^projects/[a-z0-9-]+/subscriptions/[A-Za-z][A-Za-z0-9_.~%+-]+$")
    ]
    audience: Annotated[str, StringConstraints(min_length=1, max_length=500)]
    service_account: GoogleEmail


class GoogleDriveWatchListItem(Schema):
    subscription_id: UUID
    state: str
    expires_at: datetime | None


class GoogleDriveSettings(Schema):
    notifications: Annotated[
        GoogleDriveNotifications | None,
        Field(
            title="Use Google Workspace push instead of polling",
            description=(
                "Optional replacement for polling. Use a dedicated Pub/Sub topic and push subscription, "
                "with the push token audience and service account email"
            ),
        ),
    ] = None
    subject: Annotated[
        GoogleEmail | None,
        Field(
            title="Delegated user email",
            description=(
                "A Google Workspace user for the service account to act as through domain-wide delegation, "
                "which an admin grants its client id with the drive.readonly scope, or the drive scope for "
                "connections that aren't read-only; null to act as the service account itself, which sees "
                "only what's shared with its email"
            ),
        ),
    ] = None
    read_only: Annotated[
        bool, Field(description="Offer only read tools, so bots can't create documents or comment")
    ] = True


class GoogleDriveBotSettings(Schema):
    drives: Annotated[
        list[GoogleDriveId],
        Field(
            title="Shared drive IDs",
            default_factory=list,
            description="Shared drive ids the bot may use; with none and all_drives off, it can use nothing",
        ),
    ]
    all_drives: Annotated[
        bool,
        Field(
            title="Allow all drives",
            description=(
                "Let the bot use everything the connection can see, including My Drive and files shared "
                "with it, instead of only the listed shared drives"
            ),
        ),
    ] = False


class GoogleDriveFileKind(StrEnum):
    DOCUMENT = "document"
    SPREADSHEET = "spreadsheet"
    PRESENTATION = "presentation"
    FOLDER = "folder"
    PDF = "pdf"


class GoogleDriveSearch(Schema):
    text: Annotated[
        str | None,
        StringConstraints(min_length=1, max_length=500),
        Field(description="Words to find in file names and contents"),
    ] = None
    name: Annotated[
        str | None,
        StringConstraints(min_length=1, max_length=200),
        Field(description="Text the file's name contains"),
    ] = None
    kind: Annotated[GoogleDriveFileKind | None, Field(description="Only files of this kind")] = None
    folder: Annotated[GoogleDriveId | None, Field(description="Only files directly in this folder")] = None
    drive: Annotated[GoogleDriveId | None, Field(description="Only files in this shared drive")] = None
    limit: Annotated[int, Field(ge=1, le=50)] = 20


class GoogleDriveFileRead(Schema):
    file: GoogleDriveId
    offset: Annotated[
        int, Field(ge=0, description="The character to start from, to continue reading a long file")
    ] = 0


class GoogleDriveCommentsRead(Schema):
    file: GoogleDriveId
    cursor: Annotated[
        Annotated[str, StringConstraints(pattern=COMMENT_CURSOR)] | None,
        Field(description="Where to go on from, as next_comment_cursor or next_cursor gives it"),
    ] = None


class GoogleDocCreate(Schema):
    name: Annotated[str, StringConstraints(min_length=1, max_length=200)]
    folder: Annotated[GoogleDriveId, Field(description="The folder to create the document in")]
    markdown: Annotated[
        str,
        StringConstraints(min_length=1, max_length=500000),
        Field(description="The document's content as Markdown, which Google converts to a Google Doc"),
    ]


class GoogleDriveCommentCreate(Schema):
    file: GoogleDriveId
    text: Annotated[str, StringConstraints(min_length=1, max_length=4000)]


class GoogleSharedDriveListItem(Schema):
    id: str
    name: str


class GoogleDriveFileListItem(Schema):
    version: Annotated[str | None, Field(exclude=True)] = None
    id: str
    name: str
    mime_type: str
    modified_at: datetime | None
    url: str | None
    drive: str | None
    folder: str | None


class GoogleDriveSearchDetail(Schema):
    files: list[GoogleDriveFileListItem]
    incomplete: Annotated[
        bool,
        Field(description="Google Drive has more matches or didn't search everywhere; narrow the search"),
    ]


class GoogleDriveCommentKind(StrEnum):
    DRIVE_COMMENT = "drive_comment"
    COMMENT = "comment"
    NOTE = "note"
    ANNOTATION = "annotation"
    SUGGESTION = "suggestion"


class GoogleDriveReply(Schema):
    author: str | None
    text: str
    created_at: datetime | None
    action: str | None = None


class GoogleDriveComment(Schema):
    id: str
    kind: GoogleDriveCommentKind
    author: str | None
    text: str
    created_at: datetime | None
    quoted: str | None = None
    location: str | None = None
    resolved: bool | None = None
    status: str | None = None
    replies: Annotated[list[GoogleDriveReply], Field(default_factory=list)]


class GoogleDriveExtract(Schema):
    format: str
    text: str
    comments: Annotated[list[GoogleDriveComment], Field(default_factory=list)]
    notices: Annotated[list[str], Field(default_factory=list)]


class GoogleDriveFileDetail(Schema):
    file: GoogleDriveFileListItem
    format: str
    content: str
    offset: int
    next_offset: int | None
    length: int
    comments: list[GoogleDriveComment]
    next_comment_cursor: str | None
    notices: list[str]


class GoogleDriveCommentPage(Schema):
    file: GoogleDriveFileListItem
    comments: list[GoogleDriveComment]
    next_cursor: str | None
    notices: list[str]


class GoogleDriveFileDownload(Schema):
    file: GoogleDriveId
    path: Annotated[
        str | None,
        StringConstraints(min_length=1, max_length=500),
        Field(description="Where to save it in your workspace; defaults to drive/<file id>/<file name>"),
    ] = None
    pdf: Annotated[
        bool,
        Field(
            description="Save a Google Doc, Sheet or Slides file as PDF instead of Word, Excel or PowerPoint"
        ),
    ] = False


class GoogleDriveFileDownloadDetail(Schema):
    file: GoogleDriveFileListItem
    path: str
    mime_type: str
    size: int


class GoogleDriveFileUpload(Schema):
    path: Annotated[
        str, StringConstraints(min_length=1, max_length=500), Field(description="A file in your workspace")
    ]
    folder: Annotated[GoogleDriveId, Field(description="The folder to upload it to")]
    name: Annotated[
        str | None,
        StringConstraints(min_length=1, max_length=200),
        Field(description="The name in Google Drive; defaults to the file's name"),
    ] = None
    convert: Annotated[
        bool,
        Field(
            description="Convert a Word, Excel, PowerPoint, CSV or text file to a Google Doc, Sheet or Slides"
        ),
    ] = False


class GoogleDriveFileUpdate(Schema):
    file: Annotated[GoogleDriveId, Field(description="The Google Drive file to replace the contents of")]
    path: Annotated[
        str,
        StringConstraints(min_length=1, max_length=500),
        Field(description="The workspace file with its new contents"),
    ]


class GoogleDriveCommentDetail(Schema):
    id: str
    file: GoogleDriveFileListItem


class WordReplacement(Schema):
    find: Annotated[str, StringConstraints(min_length=1, max_length=4000)]
    replace: Annotated[str, StringConstraints(max_length=10000)]
    occurrences: Annotated[int, Field(ge=1, le=100)] = 1


class WordEdit(Schema):
    path: Annotated[str, StringConstraints(min_length=1, max_length=500, pattern=r"(?i)\.docx$")]
    replacements: Annotated[list[WordReplacement], Field(min_length=1, max_length=100)]
    tracked: bool = True


class WordEditDetail(Schema):
    path: str
    replacements: int
    tracked: bool
