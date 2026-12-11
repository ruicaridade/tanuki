import re
import unicodedata
from pathlib import PurePosixPath

from pydantic_ai.workspaces import Workspace, WorkspaceError

from tanuki.plugins.slack.errors import SlackFileError
from tanuki.plugins.slack.events import SlackAttachment
from tanuki.plugins.slack.schema import SlackFile

FILE_LIMIT = 25 * 1024 * 1024
ATTACHMENTS_DIRECTORY = "attachments"
NAME_LIMIT = 120
SUFFIX_LIMIT = 16
UNSAFE_CHARACTERS = re.compile(r"[^\w.()+@ -]+")
REPEATED_SEPARATORS = re.compile(r"_{2,}")
DOWNLOADABLE_MODES = (None, "hosted", "snippet", "post")
SIZE_UNITS = (("MB", 1024 * 1024), ("KB", 1024))


def read_attachments(ts: str, files: list[SlackFile]) -> list[SlackAttachment]:
    attachments: list[SlackAttachment] = []
    taken: set[str] = set()

    for file in files:
        name = _unique_name(name=_safe_name(file=file), file_id=file.id, taken=taken)
        skipped = _skip_reason(file=file)
        taken.add(name)
        attachments.append(
            SlackAttachment(
                file_id=file.id,
                name=name,
                mimetype=file.mimetype,
                size=file.size,
                url=None if skipped is not None else file.url_private_download,
                path=None if skipped is not None else f"{ATTACHMENTS_DIRECTORY}/{ts}/{name}",
                skipped=skipped,
            )
        )

    return attachments


async def write_file(workspace: Workspace, path: str, data: bytes) -> None:
    contained = await contain(workspace=workspace, path=path)

    try:
        await workspace.write_bytes(path=contained, data=data)
    except (WorkspaceError, OSError) as error:
        raise SlackFileError(reason=f"couldn't write {path!r} in your workspace: {error}") from error


async def read_file(workspace: Workspace, path: str, limit: int) -> bytes:
    contained = await contain(workspace=workspace, path=path)

    try:
        entry = await workspace.stat(path=contained)
    except (WorkspaceError, OSError) as error:
        raise SlackFileError(reason=f"couldn't find {path!r} in your workspace: {error}") from error

    if entry.is_dir:
        raise SlackFileError(reason=f"{path!r} is a folder; share one file at a time")

    if entry.size is not None and entry.size > limit:
        raise SlackFileError(reason=f"{path!r} is larger than the {describe_size(size=limit)} limit")

    try:
        data = await workspace.read_bytes(path=contained)
    except (WorkspaceError, OSError) as error:
        raise SlackFileError(reason=f"couldn't read {path!r} from your workspace: {error}") from error

    if len(data) > limit:
        raise SlackFileError(reason=f"{path!r} is larger than the {describe_size(size=limit)} limit")

    return data


async def contain(workspace: Workspace, path: str) -> str:
    paths = workspace.paths
    parts = path.replace(paths.sep, "/").split("/")

    if paths.isabs(path) or paths.splitdrive(path)[0] or ".." in parts:
        raise SlackFileError(
            reason=f"{path!r} must be a path inside your workspace, without '..' or a leading '/'"
        )

    try:
        root = await workspace.realpath(path=await workspace.working_dir())
        target = await workspace.realpath(path=await workspace.resolve(path))
    except (WorkspaceError, OSError) as error:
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


def _safe_name(file: SlackFile) -> str:
    raw = unicodedata.normalize("NFC", file.name or file.title or file.id)
    base = PurePosixPath(raw.replace("\\", "/")).name
    cleaned = REPEATED_SEPARATORS.sub("_", UNSAFE_CHARACTERS.sub("_", base)).strip(" ._")

    if not cleaned:
        return file.id

    stem, dot, suffix = cleaned.rpartition(".")

    if not dot or len(suffix) > SUFFIX_LIMIT:
        return cleaned[:NAME_LIMIT]

    return f"{stem[: NAME_LIMIT - len(suffix) - 1]}.{suffix}"


def _unique_name(name: str, file_id: str, taken: set[str]) -> str:
    if name not in taken:
        return name

    stem, dot, suffix = name.rpartition(".")
    return f"{stem}-{file_id}.{suffix}" if dot and stem else f"{name}-{file_id}"


def _skip_reason(file: SlackFile) -> str | None:
    if file.mode not in DOWNLOADABLE_MODES:
        return "Slack doesn't host this file, so it can't be downloaded"

    if file.url_private_download is None:
        return "Slack didn't include a download link"

    if file.size is not None and file.size > FILE_LIMIT:
        return f"it's larger than the {describe_size(size=FILE_LIMIT)} limit"

    return None
