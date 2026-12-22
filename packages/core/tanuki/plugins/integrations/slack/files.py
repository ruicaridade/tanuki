import re
import unicodedata
from collections.abc import Sequence
from pathlib import PurePosixPath

from tanuki.plugins.integrations.slack.events import SlackAttachment
from tanuki.plugins.integrations.slack.schema import SlackFile

FILE_LIMIT = 25 * 1024 * 1024
ATTACHMENTS_DIRECTORY = "attachments"
NAME_BYTES = 180
SUFFIX_LIMIT = 16
UNSAFE_CHARACTERS = re.compile(r"[^\w.()+@ -]+")
REPEATED_SEPARATORS = re.compile(r"_{2,}")
DOWNLOADABLE_MODES = (None, "hosted", "snippet", "post")
SIZE_UNITS = (("MB", 1024 * 1024), ("KB", 1024))
CHECK_FILE_INFO = "check_file_info"


def read_attachments(ts: str, files: list[SlackFile]) -> list[SlackAttachment]:
    attachments: list[SlackAttachment] = []
    taken = {file.id for file in files if file.file_access == CHECK_FILE_INFO}

    for file in files:
        lookup = file.file_access == CHECK_FILE_INFO
        name = file.id if lookup else _unique_name(name=safe_name(file=file), file_id=file.id, taken=taken)
        skipped = None if lookup else skip_reason(file=file)
        taken.add(name)
        attachments.append(
            SlackAttachment(
                file_id=file.id,
                name=name,
                mimetype=file.mimetype,
                size=file.size,
                url=None if skipped is not None or lookup else download_url(file=file),
                path=None if skipped is not None else f"{ATTACHMENTS_DIRECTORY}/{ts}/{name}",
                skipped=skipped,
                lookup=lookup,
            )
        )

    return attachments


def pending_attachments(files: Sequence[SlackAttachment]) -> list[tuple[int, SlackAttachment]]:
    return [(number, file) for number, file in enumerate(files, start=1) if file.path is not None]


def download_url(file: SlackFile) -> str | None:
    return file.url_private_download or file.url_private


def skip_reason(file: SlackFile) -> str | None:
    if file.mode not in DOWNLOADABLE_MODES:
        return "Slack doesn't host this file, so it can't be downloaded"

    if download_url(file=file) is None:
        return "Slack didn't include a download link"

    if file.size is not None and file.size > FILE_LIMIT:
        return f"it's larger than the {describe_size(size=FILE_LIMIT)} limit"

    return None


def describe_size(size: int) -> str:
    for unit, scale in SIZE_UNITS:
        if size >= scale:
            return f"{f'{size / scale:.1f}'.removesuffix('.0')} {unit}"

    return f"{size} bytes"


def safe_name(file: SlackFile) -> str:
    raw = unicodedata.normalize("NFC", file.name or file.title or file.id)
    base = PurePosixPath(raw.replace("\\", "/")).name
    cleaned = REPEATED_SEPARATORS.sub("_", UNSAFE_CHARACTERS.sub("_", base)).strip(" ._")

    if not cleaned:
        return file.id

    stem, dot, suffix = cleaned.rpartition(".")

    if not dot or len(suffix) > SUFFIX_LIMIT:
        return _clip(text=cleaned, limit=NAME_BYTES)

    return f"{_clip(text=stem, limit=NAME_BYTES - len(suffix.encode()) - 1)}.{suffix}"


def _clip(text: str, limit: int) -> str:
    encoded = text.encode()
    return text if len(encoded) <= limit else encoded[:limit].decode(errors="ignore")


def _unique_name(name: str, file_id: str, taken: set[str]) -> str:
    stem, dot, suffix = name.rpartition(".")
    candidate = name
    attempt = 0

    while candidate in taken:
        attempt += 1
        tag = file_id if attempt == 1 else f"{file_id}-{attempt}"
        candidate = f"{stem}-{tag}.{suffix}" if dot and stem else f"{name}-{tag}"

    return candidate
