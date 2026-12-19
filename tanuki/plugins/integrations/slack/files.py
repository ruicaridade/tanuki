import re
import unicodedata
from pathlib import PurePosixPath

from tanuki.plugins.integrations.slack.errors import SlackFileError
from tanuki.plugins.integrations.slack.events import SlackAttachment
from tanuki.plugins.integrations.slack.schema import SlackFile
from tanuki.proto import WorkspaceFiles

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


async def write_file(workspace: WorkspaceFiles, path: str, data: bytes) -> None:
    contained = await contain(workspace=workspace, path=path)

    try:
        await workspace.write_bytes(path=contained, data=data)
    except (workspace.error, OSError) as error:
        raise SlackFileError(reason=f"couldn't write {path!r} in your workspace: {error}") from error


async def read_file(workspace: WorkspaceFiles, path: str, limit: int) -> bytes:
    contained = await contain(workspace=workspace, path=path)

    try:
        entry = await workspace.stat(path=contained)
    except (workspace.error, OSError) as error:
        raise SlackFileError(reason=f"couldn't find {path!r} in your workspace: {error}") from error

    if entry.is_dir:
        raise SlackFileError(reason=f"{path!r} is a folder; share one file at a time")

    if entry.size is not None and entry.size > limit:
        raise SlackFileError(reason=f"{path!r} is larger than the {describe_size(size=limit)} limit")

    try:
        data = await workspace.read_bytes(path=contained)
    except (workspace.error, OSError) as error:
        raise SlackFileError(reason=f"couldn't read {path!r} from your workspace: {error}") from error

    if len(data) > limit:
        raise SlackFileError(reason=f"{path!r} is larger than the {describe_size(size=limit)} limit")

    return data


async def contain(workspace: WorkspaceFiles, path: str) -> str:
    paths = workspace.paths
    parts = path.replace(paths.sep, "/").split("/")

    if paths.isabs(path) or paths.splitdrive(path)[0] or ".." in parts:
        raise SlackFileError(
            reason=f"{path!r} must be a path inside your workspace, without '..' or a leading '/'"
        )

    try:
        root = await workspace.realpath(path=await workspace.working_dir())
        target = await workspace.realpath(path=await workspace.resolve(path))
    except (workspace.error, OSError) as error:
        raise SlackFileError(reason=f"couldn't follow {path!r} in your workspace: {error}") from error

    inside = paths.normcase(target)
    outer = paths.normcase(root)

    if inside == outer or not inside.startswith(outer.rstrip(paths.sep) + paths.sep):
        raise SlackFileError(reason=f"{path!r} leads outside your workspace")

    return target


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
